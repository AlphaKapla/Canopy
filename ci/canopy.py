#!/usr/bin/env python3
"""canopy — one entry point for the git-native PSA toolchain.

A thin dispatcher: every subcommand runs the existing tool (the single
source of truth for its behaviour) and returns its exit code, so
`canopy validate` IS `ci/validate.py`, and so on.

  canopy validate [MODEL]                      schema + lint (ci/validate.py)
  canopy quantify [MODEL] [-o OUT] [--samples N [--seed S]] [--truncated C]
                                               every event tree -> JSON (ci/quantify.py)
  canopy quantify [MODEL] --target ID [ENGINE ARGS...]
                                               one fault/event tree via the engine
  canopy report [RESULTS] (--metric ID [--model MODEL] | --end-state S ...)
                                               consequence report (ci/consequence_report.py)
  canopy compare BASE.json HEAD.json           risk-delta markdown (ci/compare.py)
  canopy delta [MODEL] [--base REF] [--samples N [--seed S]]
               [--truncated C [--order-limit K]] [--viewer HTML]
                                               quantify MODEL and MODEL at git REF
                                               (default HEAD) with the same engine,
                                               then compare (bounds if --truncated);
                                               the base worktree is always removed
  canopy appendix [MODEL] [--results RESULTS] [-o OUT] [--revision REV]
                                               report appendices, markdown (ci/appendix.py)
  canopy viz [MODEL] [-o OUT] [--results RESULTS] [--base BASE [--base-results R]]
                                               HTML viewer (viz/build_viz.py)
  canopy canon [MODEL | FILE...] [--check | --write]
                                            (model files in canonical form: one way
                                             to write a model) (ci/canonical.py)
  canopy site [OUT] [--revision REV] [--no-viewers]
                                            (the documentation site: every document
                                             rendered, plus a viewer per model;
                                             derived, never committed)
                                            (ci/build_site.py)
  canopy reference                          (the checks on the reference model
                                             -- quantification, MEF and SQL round
                                             trips, the loss-of-offsite-power
                                             variants; ci/test_reference_model.py)
  canopy migrate [MODEL] [--to V] [--write] [--list]
                                            (an older model brought to the current
                                             format version; ci/migrate.py)
  canopy sql results RESULTS [MODEL] [--db FILE]
                                            (quantification results beside the
                                             model, as r_* tables; ci/sql_results.py)
  canopy sql load|dump|path|check [MODEL] [--db FILE]
                                            (an SQLite working copy of the model,
                                             written back as canonical YAML)
                                            (ci/sql_projection.py)
  canopy expand [MODEL] [--templates DIR] [--check]
                                               write the model files generated from
                                               templates/ (--check: fail unless they
                                               are up to date) (ci/expand_templates.py)
  canopy verify [--quick]                      the non-negotiable checks of CLAUDE.md:
                                               cargo test, validator, tooling tests,
                                               property harness (--quick: 12 cases,
                                               no Monte Carlo stage)

MODEL defaults to `model`, RESULTS to `results.json`. The engine binary is
engine/target/release/canopy unless CANOPY_BIN is set (build it with
`cargo build --release --manifest-path engine/Cargo.toml`).
"""
import argparse
import os
import shutil
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CI = os.path.join(ROOT, "ci")
SCHEMA = os.path.join(ROOT, "schema", "psa-model.schema.json")


def engine() -> str:
    return os.environ.get("CANOPY_BIN",
                          os.path.join(ROOT, "engine", "target", "release", "canopy"))


def py(script: str, *args) -> int:
    return subprocess.call([sys.executable, os.path.join(ROOT, script), *args])


def cmd_validate(a) -> int:
    return py("ci/validate.py", a.model, SCHEMA)


def cmd_quantify(a, extra) -> int:
    trunc = []
    if a.truncated is not None:
        trunc = ["--truncated", repr(a.truncated)]
        if a.order_limit is not None:
            trunc += ["--order-limit", str(a.order_limit)]
    elif a.truncated_relative is not None:
        trunc = ["--truncated-relative", repr(a.truncated_relative)]
        if a.relative_to and not a.target:
            trunc += ["--relative-to", a.relative_to]
        if a.order_limit is not None:
            trunc += ["--order-limit", str(a.order_limit)]
    elif a.order_limit is not None and not a.target:
        print("canopy quantify: --order-limit needs --truncated or --truncated-relative",
              file=sys.stderr)
        return 2
    if a.target:
        if a.truncated is None and a.truncated_relative is None and a.order_limit is not None:
            trunc = ["--order-limit", str(a.order_limit)]
        return subprocess.call([engine(), a.model, a.target, *trunc, *extra])
    if extra:
        print(f"canopy quantify: engine arguments {extra} need --target",
              file=sys.stderr)
        return 2
    args = [a.model, a.out, "--engine", engine()]
    if a.samples is not None:
        args += ["--samples", str(a.samples)]
        if a.seed is not None:
            args += ["--seed", str(a.seed)]
        if a.sampling:
            args += ["--sampling", a.sampling]
    if a.configurations:
        args += ["--configurations", a.configurations]
    args += trunc
    if a.samples is None and (a.seed is not None or a.sampling):
        print("canopy quantify: --seed/--sampling need --samples", file=sys.stderr)
        return 2
    return py("ci/quantify.py", *args)


def cmd_report(a) -> int:
    args = [a.results]
    if a.metric:
        args += ["--metric", a.metric, "--model", a.model]
    for s in a.end_state:
        args += ["--end-state", s]
    if a.json:
        args.append("--json")
    if a.top is not None:
        args += ["--top", str(a.top)]
    return py("ci/consequence_report.py", *args)


def cmd_compare(a) -> int:
    return py("ci/compare.py", a.base, a.head)


def git(*args, cwd=ROOT, check=True):
    return subprocess.run(["git", *args], cwd=cwd, check=check,
                          capture_output=True, text=True)


def cmd_delta(a) -> int:
    """Quantify the working-tree model and the same model path at a git
    ref with the SAME engine binary (the model is what is being diffed),
    then compare. Mirrors the CI pipeline."""
    # Resolve symlinks on both sides: git reports the resolved top level,
    # and an unresolved model path (e.g. macOS /var -> /private/var) would
    # make the relative path climb out of the worktree and silently point
    # the "base" back at the working-tree model.
    model = os.path.realpath(a.model)
    if not os.path.isdir(model):
        print(f"canopy delta: {a.model} is not a directory", file=sys.stderr)
        return 2
    try:
        top = os.path.realpath(git("rev-parse", "--show-toplevel",
                                   cwd=model).stdout.strip())
        rel = os.path.relpath(model, top)
        git("rev-parse", "--verify", f"{a.base}^{{commit}}", cwd=top)
    except subprocess.CalledProcessError as e:
        print(f"canopy delta: {e.stderr.strip() or e}", file=sys.stderr)
        return 2
    if rel == os.pardir or rel.startswith(os.pardir + os.sep):
        print(f"canopy delta: {model} is not inside the repository {top}",
              file=sys.stderr)
        return 2
    tmp = tempfile.mkdtemp(prefix="canopy-delta-")
    wt = os.path.join(tmp, "base")
    extra = []
    if a.samples is not None:
        extra = ["--samples", str(a.samples)]
        if a.seed is not None:
            extra += ["--seed", str(a.seed)]
        if a.sampling:
            extra += ["--sampling", a.sampling]
    if a.truncated is not None:
        # both sides truncated alike: the delta compares bounds (FR-42)
        extra += ["--truncated", repr(a.truncated)]
        if a.order_limit is not None:
            extra += ["--order-limit", str(a.order_limit)]
    try:
        r = git("worktree", "add", "--detach", wt, a.base, cwd=top, check=False)
        if r.returncode != 0:
            print(f"canopy delta: git worktree add failed:\n{r.stderr}",
                  file=sys.stderr)
            return 2
        head_json = os.path.join(tmp, "head.json")
        base_json = os.path.join(tmp, "base.json")
        for label, mdir, out in (("head", model, head_json),
                                 (f"base ({a.base})", os.path.join(wt, rel), base_json)):
            if os.path.realpath(mdir) == model and label != "head":
                print("canopy delta: internal: base resolves to the working "
                      "tree", file=sys.stderr)
                return 2
            if not os.path.isdir(mdir):
                print(f"canopy delta: {rel} does not exist at {a.base}",
                      file=sys.stderr)
                return 2
            print(f"== quantify {label}", file=sys.stderr)
            rc = subprocess.call([sys.executable, os.path.join(CI, "quantify.py"),
                                  mdir, out, "--engine", engine(), *extra],
                                 stdout=sys.stderr)
            if rc != 0:
                return rc
        if a.viewer:
            # the viewer with the change painted on it (FR-40)
            rc = subprocess.call([sys.executable, os.path.join(ROOT, "viz", "build_viz.py"),
                                  model, a.viewer, "--results", head_json,
                                  "--base", os.path.join(wt, rel), "--base-results", base_json],
                                 stdout=sys.stderr)
            if rc != 0:
                return rc
        if a.out:
            rc = subprocess.call([sys.executable, os.path.join(CI, "compare.py"),
                                  base_json, head_json], stdout=open(a.out, "w"))
            print(f"delta written to {a.out}", file=sys.stderr)
            return rc
        return subprocess.call([sys.executable, os.path.join(CI, "compare.py"),
                                base_json, head_json])
    finally:
        git("worktree", "remove", "--force", wt, cwd=top, check=False)
        shutil.rmtree(tmp, ignore_errors=True)


def cmd_viz(a) -> int:
    args = [a.model, a.out]
    if a.results:
        args += ["--results", a.results]
    if a.base:
        args += ["--base", a.base]
    if a.base_results:
        args += ["--base-results", a.base_results]
    return py("viz/build_viz.py", *args)


def cmd_appendix(a) -> int:
    args = [a.model, a.results, a.out]
    if a.revision:
        args += ["--revision", a.revision]
    return py("ci/appendix.py", *args)


def cmd_expand(a) -> int:
    args = ["--model", a.model, "--templates", a.templates]
    if a.check:
        args.append("--check")
    return py("ci/expand_templates.py", *args)


def cmd_canon(a) -> int:
    return py("ci/canonical.py", *(a.paths or ["model"]),
              "--write" if a.write else "--check")


def cmd_site(a) -> int:
    return py("ci/build_site.py", a.out, "--revision", a.revision,
              *(["--no-viewers"] if a.no_viewers else []),
              *(["--engine", engine()] if not a.no_viewers else []))


def cmd_reference(a) -> int:
    return py("ci/test_reference_model.py")


def cmd_migrate(a) -> int:
    return py("ci/migrate.py", *([a.model] if a.model else []),
              *(["--to", a.to] if a.to else []), *(["--write"] if a.write else []),
              *(["--list"] if a.list else []))


def cmd_sql(a) -> int:
    db = ["--db", a.db] if a.db else []
    if a.action == "results":
        if not a.args:
            print("canopy sql results: give the results file (written by `canopy quantify`)",
                  file=sys.stderr)
            return 2
        return py("ci/sql_results.py", *a.args, *db)
    return py("ci/sql_projection.py", a.action, *a.args, *db,
              *(["--force"] if a.force else []),
              *(["--no-constraints"] if a.no_constraints else []))


def cmd_verify(a) -> int:
    """The non-negotiable checks (CLAUDE.md), actually run, in order; stops
    at the first failure and says which."""
    cases = "12" if a.quick else "60"
    steps = [
        ("engine unit tests", ["cargo", "test", "--release", "--manifest-path",
                               os.path.join(ROOT, "engine", "Cargo.toml")]),
        ("engine build", ["cargo", "build", "--release", "--manifest-path",
                          os.path.join(ROOT, "engine", "Cargo.toml")]),
        ("validate the committed model", [sys.executable, os.path.join(CI, "validate.py"),
                                          os.path.join(ROOT, "model"), SCHEMA]),
        ("validate the reference model", [sys.executable, os.path.join(CI, "validate.py"),
                                          os.path.join(ROOT, "reference"), SCHEMA]),
        ("both models are in canonical form",
         [sys.executable, os.path.join(CI, "canonical.py"),
          os.path.join(ROOT, "model"), os.path.join(ROOT, "reference"), "--check"]),
        ("no database is tracked by git",
         [sys.executable, os.path.join(CI, "sql_projection.py"), "guard"]),
        ("templates expand to the committed model files",
         [sys.executable, os.path.join(CI, "expand_templates.py"), "--check",
          "--model", os.path.join(ROOT, "model"),
          "--templates", os.path.join(ROOT, "templates")]),
        ("templates expand to the committed reference model",
         [sys.executable, os.path.join(CI, "expand_templates.py"), "--check",
          "--model", os.path.join(ROOT, "reference"),
          "--templates", os.path.join(ROOT, "reference-templates")]),
    ]
    for t in ("test_validate", "test_units", "test_transfers", "test_importance",
              "test_consequence_report", "test_import_riskspectrum", "test_cli",
              "test_import_saphire",
              "test_sampling", "test_import_mef", "test_export_mef", "test_configurations",
              "test_appendix", "test_truncation", "test_relative_cutoff", "test_reorder",
              "test_ccf_uncertainty", "test_importance_uncertainty", "test_viz_diff",
              "test_viz_page",
              "test_expand", "test_truncated_pipeline", "test_house_cache",
              "test_multi_tree", "test_generate_fault_tree",
              "test_failure_models", "test_canonical", "test_migrate", "test_sql_projection",
              "test_sql_results", "test_reference_model", "test_site",
              "test_editor_support"):
        steps.append((t, [sys.executable, os.path.join(CI, f"{t}.py")]))
    prop = [sys.executable, os.path.join(CI, "property_test.py"),
            "--cases", cases, "--seed", "20260708"]
    if a.quick:
        prop += ["--mc-samples", "0"]
    steps.append((f"property harness ({cases} cases, seed 20260708"
                  f"{', no Monte Carlo stage' if a.quick else ''})", prop))
    env = dict(os.environ, CANOPY_BIN=engine())
    for i, (name, argv) in enumerate(steps, 1):
        print(f"== [{i}/{len(steps)}] {name}", flush=True)
        rc = subprocess.call(argv, cwd=ROOT, env=env)
        if rc != 0:
            print(f"canopy verify: FAILED at step {i} ({name}), exit {rc}",
                  flush=True)
            return rc
    note = (" (quick: not sufficient before committing engine/ or ci/ "
            "changes; run `canopy verify`)" if a.quick else "")
    print(f"canopy verify: all {len(steps)} steps passed{note}", flush=True)
    return 0


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(
        prog="canopy", description=__doc__.split("\n")[0],
        formatter_class=argparse.RawDescriptionHelpFormatter,
        epilog="\n".join(__doc__.split("\n")[5:]))
    sub = ap.add_subparsers(dest="cmd", required=True)

    p = sub.add_parser("validate", help="schema + reference lint")
    p.add_argument("model", nargs="?", default="model")

    p = sub.add_parser("quantify", help="quantify every event tree, or one target")
    p.add_argument("model", nargs="?", default="model")
    p.add_argument("-o", "--out", default="results.json")
    p.add_argument("--target", help="one FT-/ET- id, run directly by the engine")
    p.add_argument("--samples", type=int)
    p.add_argument("--seed", type=int)
    p.add_argument("--sampling", choices=["srs", "lhs"])
    p.add_argument("--configurations", metavar="CFG.json",
                   help="also quantify every named configuration")
    p.add_argument("--truncated", type=float, metavar="CUTOFF",
                   help="truncated minimal cut sets: bounds instead of values")
    p.add_argument("--truncated-relative", type=float, metavar="R",
                   help="truncated, keeping every cut set >= R x the metric (event trees, "
                        "FR-65) or R x P(top) (--target a fault tree, FR-47)")
    p.add_argument("--relative-to", metavar="METRIC",
                   help="the metric --truncated-relative refers to, when there are several")
    p.add_argument("--order-limit", type=int, metavar="K")

    p = sub.add_parser("report", help="consequence report for a metric or end states")
    p.add_argument("results", nargs="?", default="results.json")
    g = p.add_mutually_exclusive_group(required=True)
    g.add_argument("--metric")
    g.add_argument("--end-state", action="append", default=[])
    p.add_argument("--model", default="model")
    p.add_argument("--json", action="store_true")
    p.add_argument("--top", type=int)

    p = sub.add_parser("compare", help="risk-delta markdown for two result files")
    p.add_argument("base")
    p.add_argument("head")

    p = sub.add_parser("delta", help="working tree vs a git ref, end to end")
    p.add_argument("model", nargs="?", default="model")
    p.add_argument("--base", default="HEAD")
    p.add_argument("-o", "--out")
    p.add_argument("--viewer", metavar="HTML",
                   help="also write the model viewer with the changes shown")
    p.add_argument("--samples", type=int)
    p.add_argument("--seed", type=int)
    p.add_argument("--sampling", choices=["srs", "lhs"])
    p.add_argument("--truncated", type=float, metavar="CUTOFF",
                   help="quantify both sides by truncated cut sets: bounds")
    p.add_argument("--order-limit", type=int, metavar="K")

    p = sub.add_parser("viz", help="build the HTML viewer")
    p.add_argument("model", nargs="?", default="model")
    p.add_argument("-o", "--out", default="psa-viewer.html")
    p.add_argument("--results")
    p.add_argument("--base", help="base model directory: show what changed")
    p.add_argument("--base-results")

    p = sub.add_parser("appendix", help="report appendices from model + results")
    p.add_argument("model", nargs="?", default="model")
    p.add_argument("--results", default="results.json")
    p.add_argument("-o", "--out", default="appendix.md")
    p.add_argument("--revision")

    p = sub.add_parser("expand", help="write the model files generated from templates")
    p.add_argument("model", nargs="?", default="model")
    p.add_argument("--templates", default="templates")
    p.add_argument("--check", action="store_true")

    p = sub.add_parser("canon", help="check (default) or write the canonical form of "
                                     "model files")
    p.add_argument("paths", nargs="*", help="model directory or YAML files (default: model)")
    how = p.add_mutually_exclusive_group()
    how.add_argument("--check", action="store_true")
    how.add_argument("--write", action="store_true")

    p = sub.add_parser("site", help="build the documentation site (docs + viewers)")
    p.add_argument("out", nargs="?", default="_site")
    p.add_argument("--revision", default="main")
    p.add_argument("--no-viewers", action="store_true")

    sub.add_parser("reference", help="run the checks on the reference model")

    p = sub.add_parser("migrate", help="bring a model to the current format version")
    p.add_argument("model", nargs="?")
    p.add_argument("--to")
    p.add_argument("--write", action="store_true")
    p.add_argument("--list", action="store_true")

    p = sub.add_parser("sql", help="SQLite working copy of the model: load, edit in SQL, "
                                   "dump back as canonical YAML")
    p.add_argument("action", choices=["load", "dump", "path", "check", "results"])
    p.add_argument("--no-constraints", action="store_true",
                   help="load: tables without the schema's constraints")
    p.add_argument("args", nargs="*", metavar="MODEL | RESULTS [MODEL]")
    p.add_argument("--db", help="database file (default: .canopy/cache/<commit>/model.sqlite)")
    p.add_argument("--force", action="store_true",
                   help="dump: overwrite files edited on disk since the load")

    p = sub.add_parser("verify", help="run the non-negotiable checks")
    p.add_argument("--quick", action="store_true")

    a, extra = ap.parse_known_args(argv)
    if extra and a.cmd != "quantify":
        ap.error(f"unrecognized arguments: {' '.join(extra)}")
    if a.cmd == "quantify":
        return cmd_quantify(a, extra)
    return {"validate": cmd_validate, "report": cmd_report,
            "compare": cmd_compare, "delta": cmd_delta, "viz": cmd_viz,
            "appendix": cmd_appendix, "expand": cmd_expand, "canon": cmd_canon, "sql": cmd_sql, "migrate": cmd_migrate,
            "reference": cmd_reference, "site": cmd_site,
            "verify": cmd_verify}[a.cmd](a)


if __name__ == "__main__":
    sys.exit(main())
