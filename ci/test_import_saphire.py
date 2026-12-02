#!/usr/bin/env python3
"""The SAPHIRE MAR-D importer and exporter (FR-71).

Fixtures written by hand from the published MAR-D layouts (NUREG/CR-6952
Vol. 7, Appendix B), not taken from a SAPHIRE installation. What is
checked:

  * a small project imports, validates and quantifies to a value computed
    by hand from the four calculation types;
  * each calculation type lands on the Canopy failure model with the same
    closed form, and each uncertainty code on the Canopy distribution with
    the parameters MAR-D's single value implies;
  * a transfer becomes a reference to the other tree's top gate, and the
    gate types (AND, OR, NAND, NOR, k/n, CONT) their formulas;
  * every refusal: 30 malformed or unsupported records, each by its
    message, because an importer that guesses is worse than one that
    stops;
  * the round trip Canopy -> MAR-D -> Canopy reaches a fixed point after
    one cycle, in both forms, byte for byte.

Usage: python ci/test_import_saphire.py
"""
import os
import re
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
SCHEMA = os.path.join(ROOT, "schema", "psa-model.schema.json")
sys.path.insert(0, HERE)
import failure_models          # noqa: E402
import import_saphire          # noqa: E402
import export_saphire          # noqa: E402

try:
    import yaml
except ImportError:                                  # pragma: no cover
    print("test_import_saphire: pyyaml not installed", file=sys.stderr)
    sys.exit(2)

FAILED = []


def check(ok: bool, what: str):
    print(("  ok  " if ok else "FAIL: ") + what)
    if not ok:
        FAILED.append(what)


# --- the fixture ----------------------------------------------------------

BEI = """DEMO =
* Name ,Calc,UdC,UdT, UdValue, Prob , Lambda , Tau , Mission , Init, Flag, UdV2
PUMP-A-FTS, 1, , L, 3.0, 2.0E-3, , , , N, ,
PUMP-A-FTR, 3, , , , , 5.0E-6, , 24.0, N, ,
PUMP-B-FTS, 1, , B, 248.5, 6.0E-3, , , , N, ,
DGEN-REPAIR, 5, , , , , 1.0E-4, 8.0, , N, ,
VALVE-TEST, 7, , G, 2.0, , 2.0E-6, 720.0, , N, ,
OFFSITE-OK, F, , , , , , , , N, ,
INITIATOR, 1, , U, 2.0E-2, 1.0E-2, , , , Y, ,
^EOS
"""

BED = """DEMO =
PUMP-A-FTS, Pump A fails to start
PUMP-A-FTR, Pump A fails to run
PUMP-B-FTS, Pump B fails to start
DGEN-REPAIR, Diesel generator unavailable, repairable
VALVE-TEST, Valve fails, periodically tested
OFFSITE-OK, Offsite power available
INITIATOR, Loss of feedwater
^EOS
"""

FTL = """DEMO, COOLING =
* TOP,Cooling fails
TOP AND PUMPS SUPPORT
* PUMPS,Both pumps fail
PUMPS 2/2 PUMP-A PUMP-B
* PUMP-A,Pump A fails
PUMP-A OR PUMP-A-FTS PUMP-A-FTR
* PUMP-B,Pump B fails
PUMP-B OR PUMP-B-FTS
* SUPPORT,Support fails
SUPPORT TRAN POWER
^EOS
DEMO, POWER =
PWR-TOP OR DGEN-REPAIR VALVE-TEST
^EOS
"""

FTD = "DEMO =\nCOOLING, Cooling system\nPOWER, Power supply\n^EOS\n"
GTD = "DEMO =\nTOP, Cooling fails\nPWR-TOP, Power supply fails\n^EOS\n"
FAD = "DEMO, A hand-written MAR-D example\n"

FILES = {"DEMO.BEI": BEI, "DEMO.BED": BED, "DEMO.FTL": FTL, "DEMO.FTD": FTD,
         "DEMO.GTD": GTD, "DEMO.FAD": FAD}


def write_mard(d: str, files: dict) -> str:
    os.makedirs(d, exist_ok=True)
    for name, text in files.items():
        with open(os.path.join(d, name), "w", encoding="utf-8") as f:
            f.write(text)
    return d


def run_import(src: str, out: str):
    """(returncode, stderr) of the importer as a subprocess, so the test
    sees what a user sees."""
    r = subprocess.run([sys.executable, os.path.join(HERE, "import_saphire.py"),
                        src, out], capture_output=True, text=True)
    return r.returncode, (r.stdout + r.stderr).strip()


def load(model_dir: str, rel: str):
    with open(os.path.join(model_dir, rel), encoding="utf-8") as f:
        return yaml.safe_load(f)


def refuse(tmp: str, name: str, files: dict, fragment: str, what: str):
    """The import of `files` must fail, naming `fragment`."""
    d = write_mard(os.path.join(tmp, "r-" + name), files)
    code, out = run_import(d, os.path.join(tmp, "r-" + name + "-out"))
    check(code == 1 and fragment.lower() in out.lower(),
          f"refused: {what} (`{fragment}`)" + ("" if code == 1 and
          fragment.lower() in out.lower() else f" -- got {code}: {out[:200]}"))


def variant(**changes) -> dict:
    """The fixture with some files replaced or (None) removed."""
    out = dict(FILES)
    for k, v in changes.items():
        name = k.replace("_", ".")
        if v is None:
            out.pop(name, None)
        else:
            out[name] = v
    return out


def main() -> int:
    tmp = tempfile.mkdtemp(prefix="canopy-saphire-")
    try:
        src = write_mard(os.path.join(tmp, "mard"), FILES)
        model = os.path.join(tmp, "model")
        code, out = run_import(src, model)
        check(code == 0, f"the fixture imports ({out})")
        if code != 0:
            return 1

        # --- it is a model the rest of the toolchain accepts ------------
        r = subprocess.run([sys.executable, os.path.join(HERE, "validate.py"),
                            model, SCHEMA], capture_output=True, text=True)
        check(r.returncode == 0,
              "the imported model passes ci/validate.py"
              + ("" if r.returncode == 0 else f": {r.stdout[-300:]}"))

        be = load(model, "basic-events/basic-events.yaml")["basic_events"]
        ft = load(model, "fault-trees/ft-cooling.yaml")["fault_trees"]["FT-COOLING"]
        pw = load(model, "fault-trees/ft-power.yaml")["fault_trees"]["FT-POWER"]
        he = load(model, "house-events.yaml")["house_events"]
        man = load(model, "model.yaml")

        # --- calculation types ------------------------------------------
        check(be["BE-PUMP-A-FTS"]["failure_model"] ==
              {"type": "probability",
               "value": {"value": 2.0e-3, "unit": "per_demand"}},
              "calculation type 1 -> probability, per_demand")
        check(be["BE-PUMP-A-FTR"]["failure_model"] ==
              {"type": "rate-mission",
               "rate": {"value": 5.0e-6, "unit": "per_hour"},
               "mission_time": {"value": 24.0, "unit": "hour"}},
              "calculation type 3 -> rate-mission (rate per_hour, mission in hours)")
        check(be["BE-DGEN-REPAIR"]["failure_model"] ==
              {"type": "rate-repair",
               "rate": {"value": 1.0e-4, "unit": "per_hour"},
               "mttr": {"value": 8.0, "unit": "hour"}},
              "calculation type 5 -> rate-repair (tau is the MTTR)")
        check(be["BE-VALVE-TEST"]["failure_model"]["type"] == "rate-periodic-test"
              and be["BE-VALVE-TEST"]["failure_model"]["test_interval"]
              == {"value": 720.0, "unit": "hour"},
              "calculation type 7 -> rate-periodic-test (tau is the interval)")
        check(he == {"HE-OFFSITE-OK": {
                  "label": "Offsite power available", "default": False,
                  "external_ids": {"saphire": "OFFSITE-OK"},
                  "provenance": he["HE-OFFSITE-OK"]["provenance"]}},
              "calculation type F -> a house event defaulting to false")

        # --- uncertainty -------------------------------------------------
        check(be["BE-PUMP-A-FTS"]["uncertainty"] ==
              {"distribution": "lognormal", "error_factor": 3.0},
              "udT L -> lognormal with the same error factor")
        # mean 6e-3 with b = 248.5: alpha = 6e-3 x 248.5 / 0.994 = 1.5
        beta = be["BE-PUMP-B-FTS"]["uncertainty"]
        check(beta["distribution"] == "beta" and beta["beta"] == 248.5
              and abs(beta["alpha"] - 1.5) < 1e-12,
              "udT B -> beta, alpha = mean x b / (1 - mean) = 1.5 by hand")
        # a rate's distribution goes on the rate, not on the event
        gam = be["BE-VALVE-TEST"]["failure_model"]["rate"]["uncertainty"]
        check("uncertainty" not in be["BE-VALVE-TEST"] and gam["shape"] == 2.0
              and abs(gam["scale"] - 1.0e-6) < 1e-18,
              "udT G on a rate -> gamma on the rate: shape a, scale = mean / a")
        uni = be["BE-INITIATOR"]["uncertainty"]
        check(uni == {"distribution": "uniform", "lower": 0.0, "upper": 2.0e-2},
              "udT U -> uniform [2 x mean - upper, upper] = [0, 0.02] by hand")

        # --- logic ---------------------------------------------------------
        check(ft["top_gate"] == "GT-TOP"
              and ft["gates"]["GT-TOP"]["formula"] == {"and": ["GT-PUMPS",
                                                               "GT-SUPPORT"]},
              "the top gate is the one no other gate uses")
        check(ft["gates"]["GT-PUMPS"]["formula"] == {"and": ["GT-PUMP-A",
                                                             "GT-PUMP-B"]},
              "a 2/2 vote is an AND, not an `atleast` the schema would reject")
        check(ft["gates"]["GT-PUMP-B"]["formula"] == "BE-PUMP-B-FTS",
              "a one-input gate is a bare reference (a pass-through gate)")
        check(ft["gates"]["GT-SUPPORT"]["formula"] == pw["top_gate"] == "GT-PWR-TOP",
              "TRAN POWER -> a reference to the other tree's top gate")
        check(ft["gates"]["GT-TOP"]["external_ids"] == {"saphire": "TOP"}
              and be["BE-PUMP-A-FTS"]["external_ids"] == {"saphire": "PUMP-A-FTS"},
              "every entity keeps its SAPHIRE name in external_ids")
        check(ft["label"] == "Cooling system"
              and ft["gates"]["GT-TOP"]["label"] == "Cooling fails"
              and pw["gates"]["GT-PWR-TOP"]["label"] == "Power supply fails"
              and be["BE-DGEN-REPAIR"]["label"]
              == "Diesel generator unavailable, repairable",
              "descriptions become labels, commas inside them kept")
        check(man["model"]["id"] == "DEMO"
              and man["model"]["name"] == "A hand-written MAR-D example",
              "the .FAD record names the model")
        check(os.path.isfile(os.path.join(model, "conversion-log.md")),
              "a conversion log is written beside the model")

        # --- it quantifies to a value computed by hand --------------------
        engine = os.environ.get("CANOPY_BIN") or os.path.join(
            ROOT, "engine", "target", "release", "canopy")
        if os.path.exists(engine):
            r = subprocess.run([engine, model, "FT-COOLING", "--json"],
                               capture_output=True, text=True)
            if r.returncode != 0:
                check(False, f"the engine quantifies the import: {r.stderr[:200]}")
            else:
                import json
                got = json.loads(r.stdout)["probability"]
                pa = 1 - (1 - 2.0e-3) * (1 - failure_models.mission(5.0e-6, 24.0))
                sup = 1 - ((1 - failure_models.repair(1.0e-4, 8.0))
                           * (1 - failure_models.periodic_test(2.0e-6, 720.0)))
                want = pa * 6.0e-3 * sup
                check(abs(got / want - 1) < 1e-12,
                      f"P(top) = {got:.6e}, the hand-computed "
                      f"{want:.6e} of the four calculation types")
        else:
            print("  --  engine not built: skipping the quantification check")

        # --- the round trip ------------------------------------------------
        out1, out2 = os.path.join(tmp, "mard-1"), os.path.join(tmp, "mard-2")
        m2, m3 = os.path.join(tmp, "model-2"), os.path.join(tmp, "model-3")
        rc = subprocess.run([sys.executable, os.path.join(HERE, "export_saphire.py"),
                             model, out1], capture_output=True, text=True)
        check(rc.returncode == 0, f"the model exports to MAR-D ({rc.stderr[:200]})")
        run_import(out1, m2)
        subprocess.run([sys.executable, os.path.join(HERE, "export_saphire.py"),
                        m2, out2], capture_output=True, text=True)
        code, _ = run_import(out2, m3)
        same_mard = all(
            open(os.path.join(out1, f), encoding="utf-8").read()
            == open(os.path.join(out2, f), encoding="utf-8").read()
            for f in sorted(os.listdir(out1))) and \
            sorted(os.listdir(out1)) == sorted(os.listdir(out2))
        same_model = True
        for root, _d, files in os.walk(m2):
            for f in files:
                if f == "conversion-log.md":
                    continue
                rel = os.path.relpath(os.path.join(root, f), m2)
                other = os.path.join(m3, rel)
                if not os.path.exists(other) or \
                        open(os.path.join(root, f), encoding="utf-8").read() != \
                        open(other, encoding="utf-8").read():
                    same_model = False
        check(code == 0 and same_mard and same_model,
              "round trip: Canopy -> MAR-D -> Canopy is a fixed point after "
              "one cycle, both forms byte for byte")
        ftl = open(os.path.join(out1, "DEMO.FTL"), encoding="utf-8").read()
        check("SUPPORT TRAN POWER" in ftl,
              "a reference to another tree's top gate is exported as TRAN")

        # --- refusals --------------------------------------------------------
        refuse(tmp, "etl", {**FILES, "DEMO.ETL": "DEMO, ET =\n^EOS\n"},
               "event tree logic", "an event tree file in the export")
        refuse(tmp, "sql", {**FILES, "DEMO.SQL": "x\n"},
               "sequence logic", "a sequence logic file in the export")
        refuse(tmp, "noftl", variant(DEMO_FTL=None),
               "no .FTL", "no fault tree logic")
        refuse(tmp, "nobei", variant(DEMO_BEI=None),
               "no .BEI", "no basic event data")
        for calc, word in (("V", "value event"), ("C", "compound"),
                           ("I", "ignored"), ("S", "min cut upper bound"),
                           ("G", "seismic"), ("2", "version 6")):
            refuse(tmp, f"calc{calc}",
                   variant(DEMO_BEI=BEI.replace("PUMP-A-FTS, 1,",
                                                f"PUMP-A-FTS, {calc},")),
                   f"calculation type {calc}", f"calculation type {calc} ({word})")
        refuse(tmp, "calcx",
               variant(DEMO_BEI=BEI.replace("PUMP-A-FTS, 1,", "PUMP-A-FTS, Z,")),
               "not one of the documented codes", "an unknown calculation type")
        for udt, word in (("N", "normal"), ("H", "histogram"), ("T", "triangular")):
            refuse(tmp, f"udt{udt}",
                   variant(DEMO_BEI=BEI.replace(", L, 3.0,", f", {udt}, 3.0,")),
                   f"uncertainty type {udt}", f"uncertainty type {udt} ({word})")
        refuse(tmp, "ef1",
               variant(DEMO_BEI=BEI.replace(", L, 3.0,", ", L, 1.0,")),
               "error factor must be above 1", "a lognormal error factor of 1")
        refuse(tmp, "beta1",
               variant(DEMO_BEI=BEI.replace("PUMP-B-FTS, 1, , B, 248.5, 6.0E-3",
                                            "PUMP-B-FTS, 1, , B, 248.5, 1.0")),
               "strictly between", "a beta distribution on a mean of 1")
        refuse(tmp, "unilow",
               variant(DEMO_BEI=BEI.replace(", U, 2.0E-2, 1.0E-2",
                                            ", U, 1.0E-3, 1.0E-2")),
               "above the mean", "a uniform upper end point below the mean")
        refuse(tmp, "p2",
               variant(DEMO_BEI=BEI.replace("PUMP-A-FTS, 1, , L, 3.0, 2.0E-3",
                                            "PUMP-A-FTS, 1, , , , 2.0")),
               "outside [0, 1]", "a probability above 1")
        refuse(tmp, "nan",
               variant(DEMO_BEI=BEI.replace("2.0E-3", "two")),
               "is not a number", "a probability that is not a number")
        refuse(tmp, "nomission",
               variant(DEMO_BEI=BEI.replace("5.0E-6, , 24.0", "5.0E-6, , ")),
               "needs a mission", "calculation type 3 with no mission time")
        refuse(tmp, "fields",
               variant(DEMO_BEI=BEI.replace("PUMP-A-FTS, 1, , L, 3.0, 2.0E-3, , , , N, ,",
                                            "PUMP-A-FTS, R, 1, , L, 3.0, 2.0E-3, , , , N, ,")),
               "re-exported in the version 7 layout", "a record with too many fields")
        refuse(tmp, "dupbe",
               variant(DEMO_BEI=BEI.replace("^EOS",
                                            "PUMP-A-FTS, 1, , , , 1.0E-3, , , , N, ,\n^EOS")),
               "appears twice", "a basic event defined twice")
        refuse(tmp, "noheader",
               variant(DEMO_BED="PUMP-A-FTS, no header above me\n^EOS\n"),
               "before any", "a record before the header line")
        refuse(tmp, "tbl",
               variant(DEMO_FTL=FTL.replace("PUMP-B OR PUMP-B-FTS",
                                            "PUMP-B TBL PUMP-B-FTS")),
               "table-of-events", "a TBL gate")
        refuse(tmp, "badtype",
               variant(DEMO_FTL=FTL.replace("PUMP-B OR ", "PUMP-B XOR ")),
               "is not one this importer knows", "an unknown gate type")
        refuse(tmp, "trannowhere",
               variant(DEMO_FTL=FTL.replace("SUPPORT TRAN POWER",
                                            "SUPPORT TRAN ELSEWHERE")),
               "not in this export", "a transfer to a tree that is not there")
        refuse(tmp, "tranself",
               variant(DEMO_FTL=FTL.replace("SUPPORT TRAN POWER",
                                            "SUPPORT TRAN COOLING")),
               "its own fault tree", "a transfer to its own tree")
        refuse(tmp, "dupgate",
               variant(DEMO_FTL=FTL.replace("PWR-TOP OR DGEN-REPAIR VALVE-TEST",
                                            "PUMP-B OR DGEN-REPAIR VALVE-TEST")),
               "belongs to one tree", "the same gate name in two trees")
        refuse(tmp, "twice",
               variant(DEMO_FTL=FTL.replace("PUMP-B OR PUMP-B-FTS",
                                            "PUMP-A OR PUMP-B-FTS")),
               "defined twice", "a gate defined twice in one tree")
        refuse(tmp, "twotops",
               variant(DEMO_FTL=FTL.replace("TOP AND PUMPS SUPPORT",
                                            "TOP AND PUMPS")),
               "top gates", "a tree with two top gates")
        refuse(tmp, "unknown-input",
               variant(DEMO_FTL=FTL.replace("PUMP-B OR PUMP-B-FTS",
                                            "PUMP-B OR NOT-AN-EVENT")),
               "neither a gate", "an input that is neither gate nor event")
        refuse(tmp, "votecount",
               variant(DEMO_FTL=FTL.replace("PUMPS 2/2", "PUMPS 2/3")),
               "but has 2 inputs", "a k/n gate whose n is not its input count")
        refuse(tmp, "dupinput",
               variant(DEMO_FTL=FTL.replace("PUMP-A OR PUMP-A-FTS PUMP-A-FTR",
                                            "PUMP-A OR PUMP-A-FTS PUMP-A-FTS")),
               "same input twice", "a gate naming an input twice")
        refuse(tmp, "cont-first",
               variant(DEMO_FTL="DEMO, COOLING =\nTOP CONT A B\n^EOS\n"),
               "before any gate", "a CONT line before any gate")
        refuse(tmp, "cont-other",
               variant(DEMO_FTL=FTL.replace("PUMP-B OR PUMP-B-FTS",
                                            "PUMP-B OR PUMP-B-FTS\nPUMP-A CONT X")),
               "the gate above it", "a CONT line for another gate")

        # --- what CONT does when it is right --------------------------------
        cont = write_mard(os.path.join(tmp, "cont"), variant(
            DEMO_FTL=FTL.replace("PUMP-A OR PUMP-A-FTS PUMP-A-FTR",
                                 "PUMP-A OR PUMP-A-FTS\nPUMP-A CONT PUMP-A-FTR")))
        cm = os.path.join(tmp, "cont-model")
        code, out = run_import(cont, cm)
        ok = code == 0 and load(cm, "fault-trees/ft-cooling.yaml")["fault_trees"][
            "FT-COOLING"]["gates"]["GT-PUMP-A"]["formula"] == {
                "or": ["BE-PUMP-A-FTS", "BE-PUMP-A-FTR"]}
        check(ok, "CONT continues the gate above it, in order")

        # --- NAND, NOR and a real vote --------------------------------------
        logic = write_mard(os.path.join(tmp, "logic"), variant(
            DEMO_FTL=FTL.replace("PUMPS 2/2 PUMP-A PUMP-B",
                                 "PUMPS 2/3 PUMP-A PUMP-B PUMP-C\n"
                                 "PUMP-C NAND PUMP-A-FTS PUMP-B-FTS")))
        lm = os.path.join(tmp, "logic-model")
        code, out = run_import(logic, lm)
        g = (load(lm, "fault-trees/ft-cooling.yaml")["fault_trees"]["FT-COOLING"]
             ["gates"] if code == 0 else {})
        check(code == 0
              and g.get("GT-PUMPS", {}).get("formula") ==
              {"atleast": {"k": 2, "of": ["GT-PUMP-A", "GT-PUMP-B", "GT-PUMP-C"]}}
              and g.get("GT-PUMP-C", {}).get("formula") ==
              {"not": {"and": ["BE-PUMP-A-FTS", "BE-PUMP-B-FTS"]}},
              f"2/3 -> atleast, NAND -> not(and) ({out[:120]})")

        # --- export refusals --------------------------------------------------
        def export_refuses(change, fragment, what):
            d = os.path.join(tmp, "x-" + re.sub(r"\W+", "-", what)[:24])
            shutil.rmtree(d, ignore_errors=True)
            shutil.copytree(model, d)
            change(d)
            r = subprocess.run([sys.executable,
                                os.path.join(HERE, "export_saphire.py"), d,
                                os.path.join(d, "out")],
                               capture_output=True, text=True)
            got = (r.stdout + r.stderr).lower()
            check(r.returncode == 1 and fragment.lower() in got,
                  f"export refused: {what} (`{fragment}`)"
                  + ("" if r.returncode == 1 and fragment.lower() in got
                     else f" -- got {r.returncode}: {got[:200]}"))

        def add_event_tree(d):
            os.makedirs(os.path.join(d, "event-trees"), exist_ok=True)
            with open(os.path.join(d, "event-trees/et.yaml"), "w") as f:
                f.write("event_tree:\n  id: ET-X\n")

        def param_ref(d):
            p = os.path.join(d, "basic-events/basic-events.yaml")
            t = open(p, encoding="utf-8").read().replace(
                "value: {value: 2.0e-3, unit: per_demand}", "value: {param: PAR-X}")
            open(p, "w", encoding="utf-8").write(t)

        def per_year(d):
            p = os.path.join(d, "basic-events/basic-events.yaml")
            t = open(p, encoding="utf-8").read().replace(
                "{value: 5.0e-6, unit: per_hour}", "{value: 5.0e-6, unit: per_year}")
            open(p, "w", encoding="utf-8").write(t)

        def long_name(d):
            p = os.path.join(d, "basic-events/basic-events.yaml")
            t = open(p, encoding="utf-8").read().replace(
                "{saphire: PUMP-A-FTS}", "{saphire: " + "P" * 25 + "}")
            open(p, "w", encoding="utf-8").write(t)

        export_refuses(add_event_tree, "event_tree", "a model with event trees")
        export_refuses(param_ref, "parameter reference", "a parameter reference")
        export_refuses(per_year, "cannot be written", "a rate in per_year")
        export_refuses(long_name, "longer than the 24", "a name over 24 characters")

        print(f"\nsaphire import/export: "
              f"{'all checks passed' if not FAILED else f'{len(FAILED)} FAILED'}")
        return 1 if FAILED else 0
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
