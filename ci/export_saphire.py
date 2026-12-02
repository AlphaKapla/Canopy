#!/usr/bin/env python3
"""Export a Canopy model's fault trees as a SAPHIRE MAR-D ASCII project.

    python ci/export_saphire.py <model-dir> <out-dir> [--project NAME]

Writes the five files `ci/import_saphire.py` reads back:

    <PROJECT>.FAD   project description
    <PROJECT>.BEI   basic event information
    <PROJECT>.BED   basic event descriptions
    <PROJECT>.FTL   fault tree logic
    <PROJECT>.FTD   fault tree descriptions
    <PROJECT>.GTD   gate descriptions

This exists for two reasons: to take a Canopy fault tree into SAPHIRE,
and to close the round trip the importer is tested by -- Canopy -> MAR-D
-> Canopy must give back the same logic and the same numbers.

MAR-D's basic event record holds one calculation type, one probability,
one rate, one time and one distribution, so the export refuses anything
it cannot state exactly: a parameter reference (resolve it first), a
frequency model, a value in per_year (MAR-D's rate is per hour), a
distribution Canopy has but MAR-D does not, an `atleast` gate whose
operands are not all distinct events, and anything to do with event
trees, CCF groups or initiating events -- a MAR-D project that carried
only part of them would be a different model. Fault trees, their gates,
their basic events and their house events: those go out exactly.
"""
import argparse
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import canonical    # noqa: E402

UNC = {"lognormal": "L", "beta": "B", "gamma": "G", "uniform": "U"}


class ExportError(Exception):
    pass


def die(msg):
    raise ExportError(msg)


def load(model_dir: str) -> dict:
    """The model's YAML, merged into one mapping per kind."""
    import yaml
    out = {"basic_events": {}, "fault_trees": {}, "house_events": {},
           "parameters": {}, "model": {}, "other": []}
    for root, _dirs, files in os.walk(model_dir):
        if os.path.basename(root).startswith("."):
            continue
        for f in sorted(files):
            if not f.endswith(".yaml"):
                continue
            path = os.path.join(root, f)
            with open(path, encoding="utf-8") as fh:
                doc = yaml.safe_load(fh) or {}
            for key, val in doc.items():
                if key in out and isinstance(val, dict):
                    if key == "model":
                        out[key] = val
                    else:
                        out[key].update(val)
                elif key in ("event_trees", "event_tree", "ccf_groups"):
                    out["other"].append((f, key))
    return out


def saphire_name(canopy_id: str, entity: dict) -> str:
    """The original SAPHIRE name when the model carries one, else the ID
    without its prefix (MAR-D names are up to 24 characters)."""
    name = (entity.get("external_ids") or {}).get("saphire")
    if not name:
        name = re.sub(r"^(BE|GT|FT|HE)-", "", canopy_id)
    if len(name) > 24:
        die(f"{canopy_id}: the SAPHIRE name `{name}` is longer than the 24 "
            f"characters MAR-D allows")
    return name


def quantity(q, what: str, allowed: tuple):
    if not isinstance(q, dict) or "value" not in q:
        die(f"{what}: `{q}` is a parameter reference; MAR-D has no parameters, "
            f"so resolve it into the event before exporting")
    if q.get("unit") not in allowed:
        die(f"{what}: unit {q.get('unit')} cannot be written to MAR-D "
            f"(expected {' or '.join(allowed)})")
    return q


def bei_row(name: str, be: dict, bid: str) -> str:
    fm = be.get("failure_model") or {}
    kind = fm.get("type")
    calc, prob, lam, tau, mission = "", "", "", "", ""
    if kind == "probability":
        q = quantity(fm.get("value"), f"{bid}: probability", ("per_demand",))
        calc, prob, holder = "1", repr(float(q["value"])), q
    elif kind in ("rate-mission", "rate-repair", "rate-periodic-test"):
        rate = quantity(fm.get("rate"), f"{bid}: rate", ("per_hour",))
        field = {"rate-mission": "mission_time", "rate-repair": "mttr",
                 "rate-periodic-test": "test_interval"}[kind]
        t = quantity(fm.get(field), f"{bid}: {field}", ("hour",))
        lam = repr(float(rate["value"]))
        calc = {"rate-mission": "3", "rate-repair": "5",
                "rate-periodic-test": "7"}[kind]
        if kind == "rate-mission":
            mission = repr(float(t["value"]))
        else:
            tau = repr(float(t["value"]))
        holder = rate
    elif kind == "frequency":
        die(f"{bid}: a frequency model belongs to an initiating event, which "
            f"this export does not carry")
    else:
        die(f"{bid}: failure model `{kind}` has no MAR-D calculation type")
    unc = be.get("uncertainty") or holder.get("uncertainty")
    udt, udv = "", ""
    if unc:
        dist = unc.get("distribution")
        if dist not in UNC:
            die(f"{bid}: distribution `{dist}` has no MAR-D code")
        udt = UNC[dist]
        mean = float(holder["value"])
        if dist == "lognormal":
            udv = repr(float(unc["error_factor"]))
        elif dist == "beta":
            udv = repr(float(unc["beta"]))
        elif dist == "gamma":
            udv = repr(float(unc["shape"]))
        else:
            udv = repr(float(unc["upper"]))
            if abs((unc["lower"] + unc["upper"]) / 2.0 - mean) > 1e-12 * max(mean, 1e-30):
                die(f"{bid}: MAR-D states a uniform distribution by its upper "
                    f"end point and the event's value as its mean; this one "
                    f"is not centred on its value")
    return (f"{name}, {calc}, , {udt}, {udv}, {prob}, {lam}, {tau}, "
            f"{mission}, N, ,")


def gate_rows(gid: str, gate: dict, names: dict, tops: dict,
              extra: list) -> list:
    """The .FTL lines for one gate: `name type inputs`, CONT when long.
    `tops` maps another tree's top gate to that tree's MAR-D name: a
    reference to one is a transfer, which MAR-D writes as a gate of its
    own (`name TRAN tree`), appended to `extra` when it is one input
    among several."""
    f = gate["formula"]
    if isinstance(f, str) and f in tops:
        return [f"{names[gid]} TRAN {tops[f]}"]
    if isinstance(f, str):
        gtype, inputs = "OR", [f]          # a pass-through gate
    else:
        key, val = next(iter(f.items()))
        if key in ("and", "or"):
            gtype, inputs = key.upper(), list(val)
        elif key == "atleast":
            gtype = f"{val['k']}/{len(val['of'])}"
            inputs = list(val["of"])
        elif key == "not":
            inner = val
            if isinstance(inner, dict) and next(iter(inner)) in ("and", "or"):
                gtype = "N" + next(iter(inner)).upper()
                inputs = list(next(iter(inner.values())))
            else:
                die(f"{gid}: MAR-D has NAND and NOR, not a bare NOT")
        else:
            die(f"{gid}: formula `{key}` has no MAR-D gate type")
    out = []
    for i in inputs:
        if not isinstance(i, str):
            die(f"{gid}: a nested formula; MAR-D gates take named inputs "
                f"only, so give the sub-formula a gate of its own")
        if i not in names:
            die(f"{gid}: input {i} is not a gate, basic event or house event "
                f"of this model")
    refs = []
    for i in inputs:
        if i in tops:                     # a transfer among other inputs
            aux = f"TRAN-{tops[i]}"[:24]
            if aux not in names.values():
                extra.append(f"{aux} TRAN {tops[i]}")
                names[f"\x00aux:{i}"] = aux
            refs.append(aux)
        else:
            refs.append(names[i])
    row, line = refs, f"{names[gid]} {gtype}"
    for i, text in enumerate(row):
        if len(line) + 1 + len(text) > 250:
            out.append(line)
            line = f"{names[gid]} CONT"
        line += " " + text
    out.append(line)
    return out


def tops_of(m: dict, mine: str) -> dict:
    """{top gate ID: MAR-D tree name} for every tree but `mine`."""
    return {ft["top_gate"]: saphire_name(fid, ft)
            for fid, ft in m["fault_trees"].items() if fid != mine}


def export(model_dir: str, out_dir: str, project: str) -> list:
    m = load(model_dir)
    if m["other"]:
        kinds = sorted({k for _f, k in m["other"]})
        die(f"the model has {', '.join(kinds)}; MAR-D would carry none of "
            f"that, and a project with only the fault trees is a different "
            f"model. Export a model of fault trees only")
    if not m["fault_trees"]:
        die("the model has no fault tree")
    names = {}
    for bid, be in m["basic_events"].items():
        names[bid] = saphire_name(bid, be)
    for hid, he in m["house_events"].items():
        names[hid] = saphire_name(hid, he)
    for fid, ft in m["fault_trees"].items():
        for gid, g in (ft.get("gates") or {}).items():
            names[gid] = saphire_name(gid, g)
    seen = {}
    for cid, name in names.items():
        if name in seen:
            die(f"{cid} and {seen[name]} would both be MAR-D name `{name}`")
        seen[name] = cid

    os.makedirs(out_dir, exist_ok=True)
    w = lambda ext, text: open(os.path.join(out_dir, f"{project}.{ext}"), "w",
                               encoding="utf-8").write(text)
    label = (m["model"].get("name") or m["model"].get("id") or project)

    w("FAD", f"{project}, {label}\n")
    rows = [bei_row(names[b], be, b) for b, be in sorted(m["basic_events"].items())]
    for hid, he in sorted(m["house_events"].items()):
        rows.append(f"{names[hid]}, {'T' if he.get('default') else 'F'}, , , "
                    f", , , , , N, ,")
    w("BEI", f"{project} =\n" + "\n".join(rows) + "\n^EOS\n")
    # a description is everything after the first comma, so one inside it
    # survives the round trip; a newline would not, and there are none
    w("BED", f"{project} =\n" + "\n".join(
        f"{names[e]}, {ent.get('label', e)}"
        for e, ent in sorted(list(m["basic_events"].items())
                             + list(m["house_events"].items()))) + "\n^EOS\n")
    ftl, gtd = [], []
    for fid, ft in sorted(m["fault_trees"].items()):
        gates = ft.get("gates") or {}
        tree = saphire_name(fid, ft)
        lines = [f"{project}, {tree} ="]
        # the top gate first, then the rest in ID order (MAR-D does not
        # mind the order; the importer finds the top by reference)
        order = [ft["top_gate"]] + [g for g in sorted(gates) if g != ft["top_gate"]]
        extra = []
        for gid in order:
            if gid not in gates:
                die(f"{fid}: top gate {gid} is not one of its gates")
            lines += gate_rows(gid, gates[gid], names, tops_of(m, fid), extra)
            gtd.append(f"{names[gid]}, {gates[gid].get('label', gid)}")
        lines += extra
        lines.append("^EOS")
        ftl += lines
    w("FTL", "\n".join(ftl) + "\n")
    w("GTD", f"{project} =\n" + "\n".join(gtd) + "\n^EOS\n")
    w("FTD", f"{project} =\n" + "\n".join(
        f"{saphire_name(f, ft)}, {ft.get('label', f)}"
        for f, ft in sorted(m["fault_trees"].items())) + "\n^EOS\n")
    return sorted(os.path.join(out_dir, f) for f in os.listdir(out_dir))


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("model")
    ap.add_argument("out")
    ap.add_argument("--project", default=None,
                    help="MAR-D project name (default: the model's ID)")
    a = ap.parse_args(argv)
    project = a.project
    if project is None:
        import yaml
        with open(os.path.join(a.model, "model.yaml"), encoding="utf-8") as f:
            project = (yaml.safe_load(f).get("model") or {}).get("id", "CANOPY")
    project = re.sub(r"[^A-Z0-9-]", "-", project.upper())[:24]
    try:
        files = export(a.model, a.out, project)
    except ExportError as e:
        print(f"export_saphire: {e}", file=sys.stderr)
        return 1
    print(f"export_saphire: wrote {len(files)} file(s) to {a.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
