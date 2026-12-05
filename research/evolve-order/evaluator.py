#!/usr/bin/env python3
"""Evaluator for evolving the engine's operand order (see README.md).

OpenEvolve calls evaluate(program_path) and maximises "combined_score".
It can also be run by hand:

  evaluator.py prepare <scram-checkout>/input/Aralia   # once: import + baseline
  evaluator.py score initial_program.py [--set train|holdout|all] [--table]

What is scored: the BDD node count the engine reports for each Aralia
tree after the candidate has permuted gate operands, relative to the
default order (dfs). combined_score = 1 / geometric mean of
nodes(candidate) / nodes(dfs) over the set, so the baseline scores 1.0
and 2.0 means BDDs half the size on average.

What is gated (any failure gives combined_score 0):
  * every list the candidate returns is a permutation of that node's own
    operands (the Boolean function is unchanged by construction);
  * the engine completes every tree within the timeout and memory cap;
  * P(top) agrees with SCRAM's committed reference
    (ci/fixtures/aralia-scram-reference.json, its tolerance) AND with
    Canopy's own dfs result to 1e-9 relative.

Candidate programs are untrusted, generated code: each runs in its own
isolated interpreter (python -I) with a timeout and sees only the tree.
"""
import argparse
import copy
import json
import math
import os
import resource
import shutil
import subprocess
import sys
import tempfile

import yaml

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.environ.get("CANOPY_ROOT", os.path.dirname(os.path.dirname(HERE)))
ENGINE = os.environ.get("CANOPY_BIN", os.path.join(ROOT, "engine/target/release/canopy"))
CACHE = os.environ.get("EVOLVE_CACHE", os.path.join(HERE, ".cache"))
REFERENCE = os.path.join(ROOT, "ci/fixtures/aralia-scram-reference.json")

TIMEOUT_S = float(os.environ.get("EVOLVE_TIMEOUT", "60"))
MEM_BYTES = int(os.environ.get("EVOLVE_MEM_GIB", "4")) << 30
CANDIDATE_TIMEOUT_S = 30
SELF_TOL = 1e-9

# Training set: the trees that evolution sees. Holdout: never shown during
# evolution, checked at the end to see whether a heuristic generalises or
# has only learnt these trees. Fixed by name so runs are comparable; the
# split puts every family of the suite on both sides. das9701 (minutes,
# GBs) and nus9601 (beyond both engines) are left out of both.
TRAIN = ["baobab1", "baobab3", "cea9601", "chinese", "das9201", "das9203",
         "das9205", "das9207", "das9209", "edf9201", "edf9203", "edf9205",
         "edfpa14b", "edfpa14p", "edfpa14r", "edfpa15o", "edfpa15q",
         "elf9601", "isp9601", "isp9603", "isp9605", "isp9607"]
HOLDOUT = ["baobab2", "das9202", "das9204", "das9206", "das9208", "das9601",
           "edf9202", "edf9204", "edf9206", "edfpa14o", "edfpa14q",
           "edfpa15b", "edfpa15p", "edfpa15r", "ftr10", "isp9602", "isp9604",
           "isp9606", "jbd9601"]
SETS = {"train": TRAIN, "holdout": HOLDOUT, "all": TRAIN + HOLDOUT}


# ---------------------------------------------------------------- model I/O

def ft_file(model_dir):
    return os.path.join(model_dir, "fault-trees", "imported.yaml")


def operands_of(formula):
    """(op, k, operand list) of one formula; operands may be nested."""
    if isinstance(formula, str):
        return "ref", None, [formula]
    (op, v), = formula.items()
    if op == "atleast":
        return op, v["k"], list(v["of"])
    if op == "not":
        return op, None, [v]
    return op, None, list(v)


def flatten(gates):
    """Nodes for the candidate: every gate, and every nested sub-formula
    as a node of its own ("GT-X#0", "GT-X#1", ... in reading order)."""
    nodes = {}

    def walk(nid, formula, gid, counter):
        op, k, ops = operands_of(formula)
        ids = []
        for o in ops:
            if isinstance(o, str):
                ids.append(o)
            else:
                sub = f"{gid}#{counter[0]}"
                counter[0] += 1
                walk(sub, o, gid, counter)
                ids.append(sub)
        nodes[nid] = {"op": op, "operands": ids, **({"k": k} if k is not None else {})}

    for gid, g in gates.items():
        walk(gid, g["formula"], gid, [0])
    return nodes


def rebuild(gid, formula, perm, nodes):
    """The gate's formula with the operands of each node in perm's order."""
    def build(nid, f):
        op, k, ops = operands_of(f)
        ids = nodes[nid]["operands"]
        by_id = {}
        for i, o in zip(ids, ops):
            by_id.setdefault(i, []).append(o)
        order = perm.get(nid, ids)
        new = []
        for i in order:
            o = by_id[i].pop(0)
            new.append(o if isinstance(o, str) else build(i, o))
        if op == "ref":
            return new[0]
        if op == "not":
            return {"not": new[0]}
        if op == "atleast":
            return {"atleast": {"k": k, "of": new}}
        return {op: new}
    return build(gid, formula)


def check_permutation(perm, nodes):
    if not isinstance(perm, dict):
        return "order_operands must return a dict"
    for nid, order in perm.items():
        if nid not in nodes:
            return f"unknown node {nid!r}"
        if not isinstance(order, list) or sorted(map(str, order)) != sorted(nodes[nid]["operands"]):
            return f"{nid}: not a permutation of its operands"
    return None


# ------------------------------------------------------------------ engine

def run_engine(model_dir):
    """(json, None) or (None, failure)."""
    def limits():
        try:
            resource.setrlimit(resource.RLIMIT_AS, (MEM_BYTES, MEM_BYTES))
        except (ValueError, OSError):
            pass
    try:
        p = subprocess.run([ENGINE, model_dir, "FT-MAIN", "--json", "--prob-only"],
                           capture_output=True, text=True, timeout=TIMEOUT_S,
                           preexec_fn=limits)
    except subprocess.TimeoutExpired:
        return None, "timeout"
    if p.returncode != 0:
        return None, f"engine failed: {p.stderr.strip()[-300:] or 'crash/oom'}"
    return json.loads(p.stdout), None


# --------------------------------------------------------------- candidate

RUNNER = r"""
import importlib.util, json, sys
spec = importlib.util.spec_from_file_location("candidate", sys.argv[1])
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
tree = json.load(sys.stdin)
json.dump(m.order_operands(tree), sys.stdout)
"""


def run_candidate(program_path, tree):
    try:
        p = subprocess.run([sys.executable, "-I", "-c", RUNNER, os.path.abspath(program_path)],
                           input=json.dumps(tree), capture_output=True, text=True,
                           timeout=CANDIDATE_TIMEOUT_S, cwd=tempfile.gettempdir())
    except subprocess.TimeoutExpired:
        return None, "candidate timed out"
    if p.returncode != 0:
        return None, f"candidate raised: {p.stderr.strip()[-300:]}"
    try:
        return json.loads(p.stdout), None
    except json.JSONDecodeError:
        return None, "candidate returned no JSON"


# ---------------------------------------------------------------- commands

def prepare(aralia_dir):
    """Import every tree once and record the dfs baseline."""
    os.makedirs(CACHE, exist_ok=True)
    ref = json.load(open(REFERENCE))["trees"]
    base = {}
    for name in SETS["all"]:
        d = os.path.join(CACHE, name)
        shutil.rmtree(d, ignore_errors=True)
        subprocess.run([sys.executable, os.path.join(ROOT, "ci/import_mef.py"),
                        os.path.join(aralia_dir, f"{name}.xml"), d],
                       check=True, capture_output=True)
        j, fail = run_engine(d)
        if fail:
            sys.exit(f"{name}: baseline failed: {fail}")
        base[name] = {"nodes": j["bdd_nodes"], "p": j["probability"], "p_ref": ref[name],
                      "probs": j["basic_event_probabilities"]}
        print(f"{name:10s} nodes {j['bdd_nodes']:>10d}  P {j['probability']:.6e}")
    json.dump(base, open(os.path.join(CACHE, "baseline.json"), "w"))


def score(program_path, names):
    """{"combined_score", per-tree details, "error"?}."""
    try:
        base = json.load(open(os.path.join(CACHE, "baseline.json")))
    except FileNotFoundError:
        return {"combined_score": 0.0, "error": "run `evaluator.py prepare` first"}
    tol = json.load(open(REFERENCE))["relative_tolerance"]
    logs, rows = [], {}
    for name in names:
        src = os.path.join(CACHE, name)
        doc = yaml.safe_load(open(ft_file(src)))
        ft = doc["fault_trees"]["FT-MAIN"]
        nodes = flatten(ft["gates"])
        tree = {"top": ft["top_gate"], "nodes": nodes, "probs": base[name]["probs"]}
        perm, fail = run_candidate(program_path, copy.deepcopy(tree))
        fail = fail or check_permutation(perm, nodes)
        if fail:
            return {"combined_score": 0.0, "error": f"{name}: {fail}"}
        new = copy.deepcopy(doc)
        for gid, g in new["fault_trees"]["FT-MAIN"]["gates"].items():
            g["formula"] = rebuild(gid, g["formula"], perm, nodes)
        d = tempfile.mkdtemp(prefix=f"evolve-{name}-")
        try:
            shutil.copytree(src, d, dirs_exist_ok=True)
            with open(ft_file(d), "w") as f:
                yaml.safe_dump(new, f, sort_keys=False)
            j, fail = run_engine(d)
        finally:
            shutil.rmtree(d, ignore_errors=True)
        if fail:
            return {"combined_score": 0.0, "error": f"{name}: {fail}"}
        p, b = j["probability"], base[name]
        rel_ref = abs(p - b["p_ref"]) / max(abs(p), abs(b["p_ref"]), 1e-300)
        rel_self = abs(p - b["p"]) / max(abs(p), abs(b["p"]), 1e-300)
        if rel_ref > tol or rel_self > SELF_TOL:
            # Cannot happen if the engine is right: a permutation keeps the
            # function. Treat as an engine finding, not a bad candidate.
            return {"combined_score": 0.0,
                    "error": f"{name}: P(top) {p:.12e} vs dfs {b['p']:.12e} / SCRAM "
                             f"{b['p_ref']:.6e} -- report as an anomaly (V&V section 7)"}
        rows[name] = {"nodes": j["bdd_nodes"], "dfs_nodes": b["nodes"],
                      "ratio": j["bdd_nodes"] / b["nodes"]}
    geo = math.exp(sum(math.log(r["ratio"]) for r in rows.values()) / len(rows))
    worst = max(rows.items(), key=lambda kv: kv[1]["ratio"])
    return {"combined_score": 1.0 / geo, "geomean_node_ratio": geo,
            "worst_tree": worst[0], "worst_ratio": worst[1]["ratio"],
            "trees_smaller": sum(r["ratio"] < 1 for r in rows.values()),
            "trees_larger": sum(r["ratio"] > 1 for r in rows.values()),
            "per_tree": rows}


def evaluate(program_path):
    """OpenEvolve entry point: training set only."""
    r = score(program_path, TRAIN)
    r.pop("per_tree", None)
    return r


def main():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("prepare")
    p.add_argument("aralia_dir")
    s = sub.add_parser("score")
    s.add_argument("program")
    s.add_argument("--set", choices=SETS, default="train")
    s.add_argument("--table", action="store_true")
    a = ap.parse_args()
    if a.cmd == "prepare":
        prepare(a.aralia_dir)
        return 0
    r = score(a.program, SETS[a.set])
    rows = r.pop("per_tree", {})
    if a.table:
        print("| tree | dfs nodes | candidate nodes | ratio |\n|---|---|---|---|")
        for n, x in rows.items():
            print(f"| {n} | {x['dfs_nodes']} | {x['nodes']} | {x['ratio']:.3f} |")
    print(json.dumps(r, indent=2))
    return 0 if "error" not in r else 1


if __name__ == "__main__":
    sys.exit(main())
