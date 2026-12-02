#!/usr/bin/env python3
"""Import a SAPHIRE model from its MAR-D ASCII export into a Canopy model.

    python ci/import_saphire.py <mard-dir | file ...> <out-model>

MAR-D is SAPHIRE's documented ASCII interchange format (one file per kind
of data, comma- or space-separated records). What this reads:

  .FTL   fault tree logic      gates, their type and their inputs
  .BEI   basic event info      calculation type, probability, rate, times,
                               uncertainty distribution
  .BED   basic event names     descriptions, used as labels
  .GTD   gate descriptions     used as labels
  .FTD   fault tree names      descriptions, used as labels
  .FAD   project description   used as the model name

Everything else in a MAR-D export is **refused, not ignored**: an event
tree (.ETL/.ETG/.SQL), an end state, a change set, a compound event, a
calculation type this importer cannot reproduce exactly. A refusal names
the file, the record and what to do about it. The point is that a model
that imports is a model that means the same thing; a model that would
lose logic stops the import instead.

Mapping (SAPHIRE -> Canopy), all of it exact arithmetic, none of it an
approximation:

  calc 1  probability                 -> probability (per_demand)
  calc 3  1 - exp(-lambda x mission)  -> rate-mission
  calc 5  lambda x tau / (1 + ...)    -> rate-repair
  calc 7  1 - (1 - exp(-x)) / x       -> rate-periodic-test
  calc T  house event, failed         -> house event, default true
  calc F  house event, successful     -> house event, default false
  udT L   lognormal (error factor)    -> lognormal, same error factor
  udT B   beta (b given, mean = prob) -> beta, alpha = mean x b / (1 - mean)
  udT G   gamma (a given, mean = prob)-> gamma, shape a, scale mean / a
  udT U   uniform (upper given)       -> uniform, lower = 2 x mean - upper

Refused calculation types: V (value event), C (compound), I (ignore),
S and E (min cut upper bound of a tree), G and H (seismic). Refused
uncertainty types: N, D, C, E, H, M, S, O, T -- Canopy has no equivalent
and a substitute would be a silent change of the data.

Gate types: AND, OR, N/M (written `2/3`), NAND, NOR, TRAN (a transfer to
another tree of the same export), CONT (a continuation of the previous
gate's inputs). TBL is refused.

Every entity carries `external_ids: {saphire: <original name>}` and a
provenance block naming the file it came from, and the conversion writes
`<out-model>/conversion-log.md` listing every decision. The ID grammar is
the one `ci/import_mef.py` and `ci/import_riskspectrum.py` use.

**What this has been tested against.** Hand-written fixtures built from
the published MAR-D layouts (NUREG/CR-6952 Vol. 7, Appendix B) and the
round trip Canopy -> MAR-D -> Canopy of `ci/export_saphire.py`. It has
**not** been run against an export from SAPHIRE itself, and no result has
been cross-checked against SAPHIRE's own quantification. Until it has,
treat an imported model as a model to review, not as evidence.
See `docs/saphire-import.md`.
"""
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import canonical            # noqa: E402
import failure_models       # noqa: E402
import schema_version       # noqa: E402
from import_riskspectrum import Names            # noqa: E402  (one grammar)

READ = {".FTL": "fault tree logic", ".BEI": "basic event information",
        ".BED": "basic event descriptions", ".GTD": "gate descriptions",
        ".FTD": "fault tree descriptions", ".FAD": "project description"}

# MAR-D files this importer does not read. Refused rather than skipped:
# each one carries logic or data that would be missing from the result.
REFUSE = {
    ".ETL": "event tree logic", ".ETG": "event tree graphics and logic",
    ".ETD": "event tree descriptions", ".ETA": "event tree attributes",
    ".SQL": "sequence logic", ".SQD": "sequence descriptions",
    ".SQA": "sequence attributes", ".SQC": "sequence cut sets",
    ".ESD": "end state descriptions", ".ESL": "end state logic",
    ".GTA": "gate attributes (the gate type is already in the .FTL)",
    ".CSL": "change set logic", ".CSD": "change set descriptions",
    ".HID": "histogram descriptions", ".HIB": "histogram bins",
    ".CMP": "compound event library", ".FTC": "fault tree cut sets",
    ".RRD": "recovery rule descriptions", ".RRL": "recovery rule logic",
    ".PHD": "phase descriptions", ".BEA": "basic event attributes",
}

CALC = {"1": "probability", "3": "rate-mission", "5": "rate-repair",
        "7": "rate-periodic-test", "T": "house-true", "F": "house-false"}

CALC_REFUSED = {
    "V": "a value event (input to a compound event)",
    "C": "a compound event (its plug-in is outside the export)",
    "I": "an ignored event",
    "S": "the min cut upper bound of a fault tree",
    "E": "the min cut upper bound of an end state tree",
    "G": "a seismic event screened at a g level",
    "H": "a seismic event screened on a hazard curve",
    "2": "a version 6 calculation type (same as 3); re-export from SAPHIRE 7",
    "4": "a version 6 calculation type (same as 5); re-export from SAPHIRE 7",
    "6": "a version 6 calculation type (same as 7); re-export from SAPHIRE 7",
}

UNC_REFUSED = {
    "N": "normal", "D": "Dirichlet", "C": "chi-squared", "E": "exponential",
    "H": "histogram", "M": "maximum entropy", "S": "seismic lognormal",
    "O": "constrained non-informative", "T": "triangular",
}


def label_for(desc: str, orig: str) -> str:
    lab = (desc or "").strip()
    return lab if len(lab) >= 3 else f"{orig} (imported from SAPHIRE)"


class ImportError_(Exception):
    pass


def die(msg: str):
    raise ImportError_(msg)


class Log:
    """The conversion log: every decision, in the order it was made."""

    def __init__(self):
        self.lines: list[str] = []

    def note(self, text: str):
        self.lines.append(text)

    def write(self, path: str, inputs: list[str]):
        with open(path, "w", encoding="utf-8") as f:
            f.write("# SAPHIRE import: conversion log\n\n")
            f.write("Written by `ci/import_saphire.py` from:\n\n")
            for i in inputs:
                f.write(f"* `{os.path.basename(i)}`\n")
            f.write("\nEvery line below is a decision the importer made. "
                    "Nothing was approximated: a record it could not "
                    "reproduce exactly stopped the import.\n\n")
            for line in self.lines:
                f.write(f"* {line}\n")


# ---------------------------------------------------------------------------
# MAR-D parsing
# ---------------------------------------------------------------------------

def read_text(path: str) -> list[tuple[int, str]]:
    """Numbered, stripped lines; comments and blanks dropped. MAR-D is
    written by a DOS-era tool: CRLF and a trailing ^Z are normal."""
    with open(path, encoding="utf-8", errors="replace") as f:
        raw = f.read().replace("\r\n", "\n").replace("\r", "\n").rstrip("\x1a")
    out = []
    for n, line in enumerate(raw.split("\n"), 1):
        text = line.strip()
        if not text or text.startswith("*"):
            continue
        out.append((n, text))
    return out


def split_blocks(lines: list[tuple[int, str]], path: str):
    """MAR-D sections: a header line ending in `=`, records, then `^EOS`.
    Yields (header without the `=`, [(lineno, record)])."""
    blocks, head, body = [], None, []
    for n, text in lines:
        if text.upper() == "^EOS":
            if head is None and body:
                die(f"{os.path.basename(path)}:{n}: ^EOS without a header line")
            if head is not None:
                blocks.append((head, body))
            head, body = None, []
        elif text.startswith("^"):
            die(f"{os.path.basename(path)}:{n}: section marker {text.split()[0]} "
                f"is not part of a file this importer reads")
        elif text.endswith("=") and head is None:
            head = text[:-1].strip()
        else:
            if head is None:
                die(f"{os.path.basename(path)}:{n}: a record before any "
                    f"`project =` header line")
            body.append((n, text))
    if head is not None:
        blocks.append((head, body))      # a last section without ^EOS
    return blocks


def parse_ftl(path: str):
    """{tree name: [(lineno, gate, type, [inputs])]} from a fault tree logic
    file. The header of each block is `project, tree`."""
    trees = {}
    for head, body in split_blocks(read_text(path), path):
        parts = [p.strip() for p in head.split(",")]
        if len(parts) != 2 or not parts[1]:
            die(f"{os.path.basename(path)}: header `{head} =` is not "
                f"`project, fault tree =`")
        tree = parts[1].upper()
        if tree in trees:
            die(f"{os.path.basename(path)}: fault tree {tree} appears twice")
        rows = []
        for n, text in body:
            fields = text.split()
            if len(fields) < 2:
                die(f"{os.path.basename(path)}:{n}: `{text}` is not "
                    f"`gate type inputs...`")
            rows.append((n, fields[0].upper(), fields[1].upper(),
                         [f.upper() for f in fields[2:]]))
        if not rows:
            die(f"{os.path.basename(path)}: fault tree {tree} has no gates")
        trees[tree] = rows
    return trees


BEI_FIELDS = ["name", "calc", "udC", "udT", "udV", "prob", "lambda", "tau",
              "mission", "init", "flag", "udV2"]


def parse_bei(path: str):
    """[{field: text}] from a basic event information file, by the layout of
    NUREG/CR-6952 Vol. 7 Appendix B (12 comma-separated fields)."""
    out = []
    for _head, body in split_blocks(read_text(path), path):
        for n, text in body:
            fields = [f.strip() for f in text.split(",")]
            if len(fields) > len(BEI_FIELDS):
                die(f"{os.path.basename(path)}:{n}: {len(fields)} fields, "
                    f"{len(BEI_FIELDS)} expected ({', '.join(BEI_FIELDS)}). "
                    f"A SAPHIRE 6 export, or one carrying the FdT column, has "
                    f"to be re-exported in the version 7 layout")
            if len(fields) < 2:
                die(f"{os.path.basename(path)}:{n}: `{text}` is not a basic "
                    f"event record")
            row = dict(zip(BEI_FIELDS, fields))
            row["_line"] = n
            if not row["name"]:
                die(f"{os.path.basename(path)}:{n}: a record with no name")
            out.append(row)
    return out


def parse_pairs(path: str, what: str):
    """{name: description} from a two-column file (.BED, .GTD, .FTD)."""
    out = {}
    for _head, body in split_blocks(read_text(path), path):
        for n, text in body:
            parts = text.split(",", 1)
            name = parts[0].strip().upper()
            if not name:
                die(f"{os.path.basename(path)}:{n}: a {what} record with no name")
            out[name] = parts[1].strip() if len(parts) > 1 else ""
    return out


def parse_fad(path: str):
    """The project description: `project, description`, with no header line
    of its own (NUREG/CR-6952 Vol. 7, Appendix B)."""
    for _n, text in read_text(path):
        if text.upper() == "^EOS":
            break
        parts = text.split(",", 1)
        if parts[0].strip():
            return (parts[0].strip(),
                    parts[1].strip() if len(parts) > 1 else "")
    return None


# ---------------------------------------------------------------------------
# numbers
# ---------------------------------------------------------------------------

def num(row: dict, field: str, path: str, required: bool = True):
    text = (row.get(field) or "").strip()
    if not text:
        if required:
            die(f"{os.path.basename(path)}:{row['_line']}: {row['name']} needs "
                f"a {field} for calculation type {row['calc']}")
        return None
    try:
        v = float(text)
    except ValueError:
        die(f"{os.path.basename(path)}:{row['_line']}: {row['name']}: "
            f"{field} `{text}` is not a number")
    if v != v or v in (float("inf"), float("-inf")):
        die(f"{os.path.basename(path)}:{row['_line']}: {row['name']}: "
            f"{field} `{text}` is not finite")
    return v


def uncertainty(row: dict, mean: float, path: str, log: Log):
    """The Canopy uncertainty block for a .BEI record, or None. `mean` is
    the value MAR-D gives for the quantity the distribution is on."""
    t = (row.get("udT") or "").strip().upper()
    if not t:
        return None
    where = f"{os.path.basename(path)}:{row['_line']}: {row['name']}"
    if t in UNC_REFUSED:
        die(f"{where}: uncertainty type {t} ({UNC_REFUSED[t]}) has no Canopy "
            f"equivalent; substituting another distribution would change the "
            f"data, so the import stops here")
    v = num(row, "udV", path)
    if t == "L":
        if v <= 1:
            die(f"{where}: a lognormal error factor must be above 1, not {v}")
        return {"distribution": "lognormal", "error_factor": v}
    if t == "B":
        if not 0 < mean < 1:
            die(f"{where}: a beta distribution needs a mean strictly between "
                f"0 and 1, not {mean}")
        if v <= 0:
            die(f"{where}: the beta parameter b must be above 0, not {v}")
        alpha = mean * v / (1.0 - mean)
        log.note(f"`{row['name']}`: beta b = {v} with mean {mean:g} -> "
                 f"alpha = {alpha:g}, beta = {v:g}")
        return {"distribution": "beta", "alpha": alpha, "beta": v}
    if t == "G":
        if v <= 0:
            die(f"{where}: the gamma shape a must be above 0, not {v}")
        if mean <= 0:
            die(f"{where}: a gamma distribution needs a mean above 0")
        log.note(f"`{row['name']}`: gamma a = {v} with mean {mean:g} -> "
                 f"shape = {v:g}, scale = {mean / v:g}")
        return {"distribution": "gamma", "shape": v, "scale": mean / v}
    if t == "U":
        lower = 2.0 * mean - v
        if v <= mean:
            die(f"{where}: a uniform upper end point must be above the mean "
                f"{mean:g}, not {v}")
        if lower < 0:
            die(f"{where}: the uniform distribution implied by mean {mean:g} "
                f"and upper {v:g} starts below zero ({lower:g})")
        log.note(f"`{row['name']}`: uniform upper = {v} with mean {mean:g} -> "
                 f"[{lower:g}, {v:g}]")
        return {"distribution": "uniform", "lower": lower, "upper": v}
    die(f"{where}: uncertainty type `{t}` is not one of the documented codes")


# ---------------------------------------------------------------------------
# conversion
# ---------------------------------------------------------------------------

class Converter:
    def __init__(self, log: Log):
        self.names = Names()
        self.log = log
        self.basic_events: dict[str, dict] = {}
        self.house_events: dict[str, dict] = {}
        self.fault_trees: dict[str, dict] = {}
        self.sources: dict[str, str] = {}               # FT id -> file
        self.gate_of: dict[str, tuple[str, str]] = {}   # gate name -> (tree, id)
        self.of_name: dict[str, tuple[str, str]] = {}   # SAPHIRE name -> (kind, id)

    # -- basic events ------------------------------------------------------
    def add_basic_events(self, rows: list[dict], path: str,
                         descriptions: dict[str, str]):
        src = os.path.basename(path)
        for row in rows:
            name = row["name"].upper()
            if name in self.of_name:
                die(f"{src}:{row['_line']}: {name} appears twice in the "
                    f"basic event information")
            calc = (row.get("calc") or "1").strip().upper() or "1"
            if calc in CALC_REFUSED:
                die(f"{src}:{row['_line']}: {name} has calculation type "
                    f"{calc} -- {CALC_REFUSED[calc]}. Canopy has no equivalent, "
                    f"so the import stops rather than guess a value")
            if calc not in CALC:
                die(f"{src}:{row['_line']}: {name} has calculation type "
                    f"`{calc}`, which is not one of the documented codes")
            kind = CALC[calc]
            label = label_for(descriptions.get(name, ""), name)
            prov = {"source": f"imported from {src}",
                    "justification": f"SAPHIRE MAR-D import "
                                     f"(ci/import_saphire.py), calculation "
                                     f"type {calc}"}
            if kind in ("house-true", "house-false"):
                hid = self.names.get("HE", name)
                self.house_events[hid] = {
                    "label": label, "default": kind == "house-true",
                    "external_ids": {"saphire": name}, "provenance": prov}
                self.of_name[name] = ("house", hid)
                self.log.note(f"`{name}`: calculation type {calc} -> house "
                              f"event `{hid}`, default "
                              f"{str(kind == 'house-true').lower()}")
                continue
            bid = self.names.get("BE", name)
            fm, mean, holder = self.failure_model(kind, row, path)
            entry = {"label": label, "failure_model": fm}
            unc = uncertainty(row, mean, path, self.log)
            if unc:
                # Canopy puts a distribution on the quantity it belongs to:
                # the probability for type 1, the failure rate for 3, 5 and
                # 7 -- the value MAR-D states the distribution's mean for.
                if holder == "value":
                    entry["uncertainty"] = unc
                else:
                    fm[holder]["uncertainty"] = unc
                    self.log.note(f"`{name}`: the {unc['distribution']} "
                                  f"distribution is on the failure rate, the "
                                  f"quantity calculation type {calc} is "
                                  f"computed from")
            entry["external_ids"] = {"saphire": name}
            entry["provenance"] = prov
            if (row.get("init") or "").strip().upper() == "Y":
                self.log.note(f"`{name}`: flagged as an initiating event in "
                              f"SAPHIRE; imported as an ordinary basic event, "
                              f"since its event trees are not part of this "
                              f"import")
            self.basic_events[bid] = entry
            self.of_name[name] = ("basic", bid)

    def failure_model(self, kind: str, row: dict, path: str):
        """(failure_model block, the mean the uncertainty is centred on)."""
        if kind == "probability":
            p = num(row, "prob", path)
            if not 0 <= p <= 1:
                die(f"{os.path.basename(path)}:{row['_line']}: {row['name']}: "
                    f"probability {p} is outside [0, 1]")
            return ({"type": "probability",
                     "value": {"value": p, "unit": "per_demand"}}, p, "value")
        rate = num(row, "lambda", path)
        if rate < 0:
            die(f"{os.path.basename(path)}:{row['_line']}: {row['name']}: "
                f"a failure rate cannot be negative")
        if kind == "rate-mission":
            t = num(row, "mission", path)
            field, key = "mission", "mission_time"
        elif kind == "rate-repair":
            t = num(row, "tau", path)
            field, key = "tau", "mttr"
        else:
            t = num(row, "tau", path)
            field, key = "tau", "test_interval"
        if t <= 0:
            die(f"{os.path.basename(path)}:{row['_line']}: {row['name']}: "
                f"{field} must be above 0 for calculation type {row['calc']}")
        fm = {"type": kind,
              "rate": {"value": rate, "unit": "per_hour"},
              key: {"value": t, "unit": "hour"}}
        # for these types MAR-D's distribution is on the failure rate: it is
        # the quantity the type is computed from, and the probability the
        # record also carries is derived from it
        return fm, rate, "rate"

    # -- fault trees -------------------------------------------------------
    def one_tree(self, tree: str, rows: list, src: str, gate_desc: dict,
                 tree_desc: dict, all_trees: set):
        """One .FTL block -> one Canopy fault tree, its gates nested in it."""
        defined, order, last = {}, [], None
        for n, gate, gtype, inputs in rows:
            if gtype == "CONT":
                if last is None:
                    die(f"{src}:{n}: a CONT line before any gate")
                if gate != last:
                    die(f"{src}:{n}: CONT continues `{gate}`, but the gate "
                        f"above it is `{last}`")
                defined[last][1].extend(inputs)
                continue
            if gate in defined:
                die(f"{src}:{n}: gate {gate} is defined twice in {tree}")
            if gate in self.gate_of:
                die(f"{src}:{n}: gate {gate} is defined in fault tree "
                    f"{self.gate_of[gate][0]} as well; a gate belongs to one "
                    f"tree, and the two definitions would collide")
            if gate in self.of_name:
                die(f"{src}:{n}: {gate} is both a gate and a basic event")
            defined[gate] = (gtype, list(inputs), n)
            order.append(gate)
            last = gate
        used = {i for _t, inputs, _n in defined.values() for i in inputs}
        tops = [g for g in order if g not in used]
        if len(tops) != 1:
            die(f"{src}: fault tree {tree} has {len(tops)} top gates "
                f"({', '.join(tops) or 'none'}); a MAR-D fault tree has one")
        for gate in order:
            self.gate_of[gate] = (tree, self.names.get("GT", gate))
        fid = self.names.get("FT", tree)
        gates = {}
        for gate in order:
            gtype, inputs, n = defined[gate]
            gid = self.gate_of[gate][1]
            gates[gid] = {
                "label": label_for(gate_desc.get(gate, ""), gate),
                "formula": self.formula(tree, gate, gtype, inputs, defined, n,
                                        src, all_trees),
                "external_ids": {"saphire": gate}}
        self.fault_trees[fid] = {
            "label": label_for(tree_desc.get(tree, ""), tree),
            "top_gate": self.gate_of[tops[0]][1],
            "gates": gates,
            "external_ids": {"saphire": tree}}
        self.sources[fid] = src

    def formula(self, tree, gate, gtype, inputs, defined, n, src, all_trees):
        if gtype == "TRAN":
            if len(inputs) != 1:
                die(f"{src}:{n}: a TRAN gate names one fault tree, "
                    f"{len(inputs)} given")
            target = inputs[0]
            if target not in all_trees:
                die(f"{src}:{n}: {gate} transfers to fault tree {target}, "
                    f"which is not in this export; export it too, or the "
                    f"model would be missing that logic")
            if target == tree:
                die(f"{src}:{n}: {gate} transfers to its own fault tree")
            # the target's top gate; patched once every tree is read
            return TRANSFER + self.names.get("FT", target)
        if gtype == "TBL":
            die(f"{src}:{n}: {gate} is a table-of-events (TBL) gate, which "
                f"Canopy has no equivalent for")
        if not inputs:
            die(f"{src}:{n}: gate {gate} has no inputs")
        refs = [self.input_ref(tree, i, defined, n, src) for i in inputs]
        if len(refs) != len(set(refs)):
            die(f"{src}:{n}: gate {gate} names the same input twice")
        if gtype in ("AND", "OR"):
            return refs[0] if len(refs) == 1 else {gtype.lower(): refs}
        if gtype in ("NAND", "NOR"):
            inner = refs[0] if len(refs) == 1 else {gtype[1:].lower(): refs}
            return {"not": inner}
        m = re.fullmatch(r"(\d+)\s*/\s*(\d+)", gtype)
        if m:
            k, of = int(m.group(1)), int(m.group(2))
            if of != len(refs):
                die(f"{src}:{n}: {gate} is {k}/{of} but has {len(refs)} inputs")
            if not 1 <= k <= of:
                die(f"{src}:{n}: {gate} is {k}/{of}, which is not a vote")
            if k == 1:
                return {"or": refs} if len(refs) > 1 else refs[0]
            if k == of:
                return {"and": refs} if len(refs) > 1 else refs[0]
            return {"atleast": {"k": k, "of": refs}}
        die(f"{src}:{n}: gate type `{gtype}` is not one this importer knows "
            f"(AND, OR, NAND, NOR, N/M, TRAN, CONT)")

    def input_ref(self, tree, name, defined, n, src):
        if name in defined:
            return self.gate_of[name][1]
        kind_id = self.of_name.get(name)
        if kind_id is None:
            die(f"{src}:{n}: `{name}` is neither a gate of fault tree {tree} "
                f"nor an event of the .BEI file")
        return kind_id[1]


TRANSFER = "\x00transfer:"


def patch_transfers(cv: Converter):
    """A TRAN was recorded as a marker and the target fault tree's ID, since
    that tree may not have been read yet. Every tree is known now: point
    each transfer at the target's top gate."""
    def fix(f):
        if isinstance(f, str):
            if f.startswith(TRANSFER):
                return cv.fault_trees[f[len(TRANSFER):]]["top_gate"]
            return f
        key, val = next(iter(f.items()))
        if key == "not":
            return {"not": fix(val)}
        if key == "atleast":
            return {"atleast": {"k": val["k"], "of": [fix(x) for x in val["of"]]}}
        return {key: [fix(x) for x in val]}

    for ft in cv.fault_trees.values():
        for g in ft["gates"].values():
            g["formula"] = fix(g["formula"])


# ---------------------------------------------------------------------------
# output
# ---------------------------------------------------------------------------

def write_model(cv: Converter, out_dir: str, project, inputs: list[str]):
    os.makedirs(f"{out_dir}/basic-events", exist_ok=True)
    os.makedirs(f"{out_dir}/fault-trees", exist_ok=True)

    def by_key(o):
        if isinstance(o, dict):
            return {k: by_key(o[k]) for k in sorted(o)}
        return [by_key(x) for x in o] if isinstance(o, list) else o

    def dump(path, obj):
        with open(path, "w", encoding="utf-8") as f:
            f.write(canonical.dump(by_key(obj)))

    dump(f"{out_dir}/basic-events/basic-events.yaml",
         {"basic_events": cv.basic_events})
    for fid, ft in cv.fault_trees.items():
        dump(f"{out_dir}/fault-trees/{fid.lower()}.yaml", {"fault_trees": {fid: ft}})
    dump(f"{out_dir}/house-events.yaml", {"house_events": cv.house_events})
    dump(f"{out_dir}/parameters.yaml", {"parameters": {}})
    dump(f"{out_dir}/model.yaml", {
        "schema_version": schema_version.CURRENT,
        "model": {"id": Names.sanitize(project[0])[:40] if project
                        else "SAPHIRE-IMPORT",
                  "name": (project[1] if project and project[1] else
                           "imported from " + ", ".join(
                               os.path.basename(i) for i in inputs)),
                  "risk_metrics": []},
        "includes": {"parameters": ["parameters.yaml"],
                     "basic_events": ["basic-events/*.yaml"],
                     "fault_trees": ["fault-trees/*.yaml"],
                     "house_events": ["house-events.yaml"]}})


def collect(f, acc: set):
    if isinstance(f, str):
        acc.add(f)
        return acc
    key, val = next(iter(f.items()))
    if key == "not":
        collect(val, acc)
    elif key == "atleast":
        for x in val["of"]:
            collect(x, acc)
    else:
        for x in val:
            collect(x, acc)
    return acc


# ---------------------------------------------------------------------------
# driver
# ---------------------------------------------------------------------------

def gather(paths: list[str]) -> dict[str, list[str]]:
    """{extension: [file]} for the files this importer reads; refuse the
    MAR-D files it does not."""
    files = []
    for p in paths:
        if os.path.isdir(p):
            files += [os.path.join(p, f) for f in sorted(os.listdir(p))
                      if os.path.isfile(os.path.join(p, f))]
        elif os.path.isfile(p):
            files.append(p)
        else:
            die(f"{p}: no such file or directory")
    out: dict[str, list[str]] = {}
    for f in files:
        ext = os.path.splitext(f)[1].upper()
        if ext in REFUSE:
            die(f"{os.path.basename(f)}: a {REFUSE[ext]} file. This importer "
                f"reads fault trees and basic events only "
                f"({', '.join(sorted(READ))}); importing the rest of the "
                f"project would silently drop that logic. Remove the file "
                f"from the import if its content is genuinely not wanted")
        if ext in READ:
            out.setdefault(ext, []).append(f)
    if ".FTL" not in out:
        die("no .FTL file: there is no fault tree logic to import")
    if ".BEI" not in out:
        die("no .BEI file: there is no basic event data to import")
    for ext in (".BEI", ".FAD"):
        if len(out.get(ext, [])) > 1:
            die(f"{len(out[ext])} {ext} files; one project at a time")
    return out


def convert(paths: list[str], out_dir: str) -> Log:
    log = Log()
    files = gather(paths)
    inputs = [f for ext in sorted(files) for f in files[ext]]
    descriptions, gate_desc, tree_desc = {}, {}, {}
    for f in files.get(".BED", []):
        descriptions.update(parse_pairs(f, "basic event"))
    for f in files.get(".GTD", []):
        gate_desc.update(parse_pairs(f, "gate"))
    for f in files.get(".FTD", []):
        tree_desc.update(parse_pairs(f, "fault tree"))
    project = parse_fad(files[".FAD"][0]) if ".FAD" in files else None

    cv = Converter(log)
    bei = files[".BEI"][0]
    rows = parse_bei(bei)
    cv.add_basic_events(rows, bei, descriptions)
    log.note(f"{len(cv.basic_events)} basic event(s) and "
             f"{len(cv.house_events)} house event(s) from "
             f"`{os.path.basename(bei)}`")
    trees = {}
    for f in files[".FTL"]:
        for tree, rows_ in parse_ftl(f).items():
            if tree in trees:
                die(f"fault tree {tree} appears in two .FTL files")
            trees[tree] = (rows_, f)
    merged = {t: r for t, (r, _f) in trees.items()}
    for tree, (rows_, f) in trees.items():
        cv.one_tree(tree, rows_, os.path.basename(f), gate_desc, tree_desc,
                    set(merged))
    patch_transfers(cv)
    gate_count = sum(len(ft["gates"]) for ft in cv.fault_trees.values())
    log.note(f"{len(cv.fault_trees)} fault tree(s) and {gate_count} gate(s) "
             f"from {', '.join(os.path.basename(f) for f in files['.FTL'])}")
    referenced = set()
    for ft in cv.fault_trees.values():
        for g in ft["gates"].values():
            collect(g["formula"], referenced)
    unused = [b for b in cv.basic_events if b not in referenced]
    if unused:
        log.note(f"{len(unused)} basic event(s) are in the .BEI but in no "
                 f"fault tree: {', '.join(sorted(unused)[:8])}"
                 + (" ..." if len(unused) > 8 else ""))
    write_model(cv, out_dir, project, inputs)
    log.write(os.path.join(out_dir, "conversion-log.md"), inputs)
    return log


def main(argv=None) -> int:
    argv = list(sys.argv[1:] if argv is None else argv)
    if len(argv) < 2 or argv[0] in ("-h", "--help"):
        print(__doc__)
        return 0 if argv and argv[0] in ("-h", "--help") else 2
    *paths, out_dir = argv
    try:
        log = convert(paths, out_dir)
    except ImportError_ as e:
        print(f"import_saphire: {e}", file=sys.stderr)
        return 1
    print(f"import_saphire: wrote {out_dir} "
          f"({len(log.lines)} note(s) in conversion-log.md)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
