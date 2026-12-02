# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this project is

Canopy is a git-native Probabilistic Safety Assessment (PSA) tool. PSA models (nuclear/industrial risk models with fault trees and event trees) are authored as YAML source code, validated in CI, and quantified exactly using a Rust BDD (Binary Decision Diagram) engine. Derived artifacts (cut sets, frequencies, HTML viewer) are never committed.

## Non-negotiable rules

This is safety software; these override convenience. Do not skip them even for "trivial" changes.

1. **Test before committing.** Any change under `engine/` or `ci/` requires: `cargo test --release --manifest-path engine/Cargo.toml` AND `python ci/property_test.py --cases 60 --seed 20260708`, both green, *actually run* — never assumed.
2. **V&V living-document rule.** Any change to verified behavior (algorithms, output semantics, validated tools) must update `docs/verification-validation.md` **in the same commit**: requirements (§3), evidence (§4/§5), the traceability matrix (§8), and Appendix A commands as applicable.
3. **Anomaly log.** Any defect found — in the engine, the oracle, or the harness itself — gets an entry in V&V §7 (found-by, root cause, disposition), including cases where the *reference* was wrong, not the engine.
4. **Provenance rule.** Any change to a numeric value in `model/` must update that entity's `provenance` block (source + justification) in the same commit.
5. **Documentation honesty.** Closing a gap must delete/amend the corresponding `docs/limitations.md` entry in the same PR. Docs describe the software as it *is*; overselling is worse than silence here.
6. **Never commit derived artifacts**: quantification results, `delta.md`, `psa-viewer.html`, `engine/target/`, `property-failure-*/`. Regenerate, don't store.
7. **Commit messages carry verification evidence** (what was run, key numbers). See `git log` for the house style.
8. **Cargo.lock pins are deliberate** (V&V NFR-1: bit-for-bit reproducibility from a tag). Do not bump Rust dependencies casually; a dep bump is a reviewed change with test evidence, not housekeeping.

## Validation status (the bar any change must keep clearing)

Six independent evidence legs, detailed in `docs/verification-validation.md`:
unit tests with hand-computed references → brute-force truth-table oracle →
partition property (Σ P(seq) = 1) → randomized property harness (in CI per PR)
→ SCRAM cross-verification (demo + 100 generated models, every sequence;
prime-implicant sets of the non-coherent ones) → Aralia industrial suite
**42/43 exact P(top) agreement** (every push, committed SCRAM references)
+ exact MEF round trip (12 digits) + every value SCRAM's own test suite
publishes for the inputs Canopy imports (22 fault trees, 13 event-tree
end states, 2 Monte Carlo results). The one Aralia exception, nus9601, is beyond both engines
(Canopy bounds it by truncation instead).

## Commands

### One entry point: `python ci/canopy.py`
```bash
python ci/canopy.py verify            # the non-negotiable checks, in order (use before committing)
python ci/canopy.py verify --quick    # fast subset while iterating (NOT sufficient to commit)
python ci/canopy.py delta             # working-tree model vs HEAD, as the PR comment would show
python ci/canopy.py validate | quantify | report | compare | viz | appendix   # thin wrappers
```
Thin dispatcher (FR-26): each subcommand runs the tool below unchanged;
`ci/test_cli.py` checks byte-identical output and `delta` end to end.

### Validation (Python, no build needed)
```bash
pip install pyyaml jsonschema
python ci/validate.py model schema/psa-model.schema.json
python ci/test_validate.py      # validator regression suite
python ci/canopy.py canon [--write]   # model files in canonical form (FR-59); CI runs the check
python ci/test_canonical.py     # the canonical writer
python ci/canopy.py migrate [--write] [--list]   # older model -> current format version (FR-62)
python ci/test_migrate.py       # the version pin and the migration machinery
python ci/canopy.py sql load | path | dump   # SQLite working copy under .canopy/ (FR-60; never committed)
python ci/canopy.py sql check        # foreign keys + the validator on the model in the database (FR-63)
#   sql load --no-constraints: tables without the schema's constraints (a model not valid yet)
python ci/test_sql_projection.py     # the SQL projection
python ci/canopy.py sql results head.json    # results as r_* tables beside the model (FR-61)
python ci/test_sql_results.py        # results tables (needs the engine)
python ci/canopy.py expand      # regenerate model files from templates/ (then commit them)
python ci/canopy.py expand --check   # CI: generated files must match their templates
python ci/test_editor_support.py   # editor schemas, globs and snippets (FR-68, docs/editor.md)
python ci/canopy.py site [OUT] [--revision REV] [--no-viewers]   # the docs site (FR-67; pip install markdown)
python ci/test_site.py          # the site builder
python ci/canopy.py reference   # the reference model's checks (FR-66; needs the engine)
#   the reference model lives in reference/ (templates in reference-templates/):
#   python ci/canopy.py validate reference | quantify reference out.json | ...
#   after editing it: canon model reference --write, and expand reference
#     --templates reference-templates
```

### Build the engine
```bash
cargo build --release --manifest-path engine/Cargo.toml
# Binary lands at engine/target/release/canopy
```

### Quantify a single fault tree or event tree
```bash
engine/target/release/canopy model FT-RHR
engine/target/release/canopy model FT-RHR --json
engine/target/release/canopy model ET-SLOCA --json
engine/target/release/canopy model ET-A,ET-B --json   # several trees, one process, one compiler (FR-44)
engine/target/release/canopy model ET-SLOCA --house HE-ECC-TRAIN-A-OOS=true --json
# --prob-only skips cut sets + Birnbaum (for big/imported trees)
# --mcs-limit N caps enumeration; 0 skips cut sets entirely
engine/target/release/canopy model ET-SLOCA --samples 10000 --seed 20260708
# --reorder: dynamic sifting (memory for time; results to rounding)
# CCF factor uncertainty: factor_uncertainty: {distribution: dirichlet,
#   concentration: N} on a group; tests: python ci/test_ccf_uncertainty.py
# Monte Carlo over parameter uncertainty; --keep-samples emits every draw;
# --sampling lhs for Latin hypercube (pairing needs same N, seed, method)
# --importance-uncertainty K: FV/RAW/RRW/Birnbaum distributions for each
# metric's K highest-FV events (event trees, per tree)
```

### Quantify all event trees (writes merged JSON)
```bash
python ci/quantify.py model head.json
python ci/quantify.py model head.json --samples 10000 --seed 20260708  # + uncertainty
python ci/quantify.py model head.json --prime-implicants   # non-coherent sequences: primes
python ci/quantify.py model head.json --configurations cfg.json   # named configurations
python ci/quantify.py model head.json --samples 10000 --importance-uncertainty 10   # model-wide importance distributions
python ci/quantify.py model head.json --truncated 1e-12   # bounds, not values (FR-42); reports read them via ci/bounds.py
python ci/quantify.py model head.json --truncated-relative 1e-6 [--relative-to CDF]   # every cut set >= R x metric kept (FR-65)
python ci/quantify.py model head.json --one-process   # all event trees in one engine process, one compiler (FR-44)
# Override engine path: CANOPY_BIN=... python ci/quantify.py model head.json
```

### Consequence report: minimal cut sets + basic-event importance for CD/CDF etc.
```bash
python ci/quantify.py model head.json
python ci/consequence_report.py head.json --metric CDF --model model
# or by raw end-state, no model.yaml lookup needed:
python ci/consequence_report.py head.json --end-state CD --json
```
Pools every qualifying sequence's cut sets (across all event trees) into one
ranked table, plus a BDD-exact basic-event importance table (FV, RAW, RRW,
Birnbaum; minimal-cut-set FV beside it for comparison). The engine emits,
per metric and per end state, exact conditional frequencies F(x=1)/F(x=0)
from cofactor passes over each sequence's flat plan; `ci/importance.py`
sums them across event trees (exact: frequencies are multilinear). Tested
by `ci/test_consequence_report.py`, `ci/test_importance.py` (hand-computed
fixtures), engine unit tests, and the property harness oracle.

### Full local CI pipeline (validate → build → quantify → compare base vs head)
```bash
python ci/validate.py model schema/psa-model.schema.json
cargo build --release --manifest-path engine/Cargo.toml
python ci/quantify.py model head.json
git worktree add /tmp/base main
python ci/quantify.py /tmp/base/model base.json
python ci/compare.py base.json head.json
git worktree remove /tmp/base
```

### Property-based tests (engine vs brute-force oracle)
```bash
python ci/property_test.py --cases 60 --seed 20260708
# Failing cases are preserved in property-failure-seed<S>-case<N>/ for repro
# (uncertainty-stage failures in ...-case<N>-uncertainty/); --mc-samples 0
# skips the Monte Carlo stage for a quick logic-only run
```

### Special functions vs SciPy (on demand, needs `pip install scipy`)
```bash
python ci/crosscheck_special_functions.py
```

### Aralia regression (no SCRAM needed: reference values committed; CI job `aralia` on every push)
```bash
python ci/aralia_regression.py <scram-checkout>/input/Aralia   # 42 trees vs ci/fixtures/aralia-scram-reference.json
python ci/aralia_regression.py <scram-checkout>/input/Aralia --truncated 1e-10   # SCRAM's P(top) within the bounds
```

### Truncated quantification (coherent fault trees too large for the exact BDD)
```bash
engine/target/release/canopy model FT-RHR --truncated 1e-12 [--order-limit K] --json
engine/target/release/canopy model ET-SLOCA --truncated 1e-9 --json   # sequence + metric bounds
engine/target/release/canopy model FT-RHR --truncated-relative 1e-6 --json   # keeps every MCS >= 1e-6 x P(top) (FR-47)
# retained = exactly the MCS with P >= cutoff; probability_lower_bound (exact
# union of them) <= P(top) <= probability_upper_bound; no "probability" field
python ci/test_truncation.py     # hand-computed bounds + every refusal
# --lost-budget N (default 8388608; 0 = covering terms only): dropped products
# kept exactly and lost terms multiplied through AND gates (FR-58)
# --lower-budget N (default 4194304; 0 unlimited): retained union's BDD and
# lost-term filtering within budget, else Bonferroni / partial / single (FR-56);
# the upper bound on that union is then the min-cut bound over blocks of
# cut sets whose own unions are exact (FR-70, retained_upper_* in the JSON)
```

### Synthetic full-scope benchmark (v0.3 exit; on demand, needs only the engine)
```bash
python ci/generate_fault_tree.py out.xml --structure psa --basic-events 40000 --seed 1   # ~21k gates
python ci/benchmark_synthetic.py --sizes 1000,5000,40000 --seeds 1,2,3 --truncated 1e-8   # FR-57
python ci/benchmark_synthetic.py --structure random --sizes 200,1000 --report-only        # published-benchmark parameters
```

### Cross-verification against SCRAM (needs `scram` on PATH; build recipe in .github/workflows/crosscheck.yml)
```bash
python ci/crosscheck_scram.py --cases 25
python ci/benchmark_mef.py <scram>/input/Aralia --timeout 120
```

### MEF import vs SCRAM's own test suite (reference values committed; CI job `aralia`)
```bash
python ci/import_mef.py a.xml [b.xml ...] out-model [--mission-time 8760]   # several files = one model (FR-51)
python ci/scram_suite_regression.py <scram-checkout>     # needs input/ and tests/input/ at b85b789
python ci/test_import_mef.py                             # hand fixtures + every refusal
```
Split fractions, named branches, links, private names, constant
expressions, lognormal/gamma/beta/uniform distributions (FR-52, at their
means; a distribution parameter stays a shared Canopy parameter) and
`<exponential>` events (rate-mission; `<system-mission-time/>` needs
`--mission-time`, never assumed) import; instructions, rules, normal or
histogram distributions, distributions inside arithmetic and one-path
forks are refused. Every bundled SCRAM input must import or be
refused with a message (the imported set is pinned in
`ci/fixtures/scram-suite-reference.json`; update it deliberately).

### Import a SAPHIRE model from its MAR-D export (docs/saphire-import.md)
```bash
python ci/import_saphire.py <mard-dir|files...> out-model   # fault trees + basic events
python ci/export_saphire.py model out-dir [--project NAME]  # the six files back
python ci/test_import_saphire.py     # hand fixtures, the round trip, every refusal
```
Reads .FTL/.BEI/.BED/.GTD/.FTD/.FAD; **refuses** every other MAR-D file
(event trees, sequences, end states, change sets, recovery rules,
compound events) rather than dropping that logic. Calculation types
1/3/5/7 land on probability / rate-mission / rate-repair /
rate-periodic-test (the same closed forms), T and F on house events;
V, C, I, S, E, G, H and the v6 codes are refused. Distributions L/B/G/U
map to lognormal/beta/gamma/uniform, the MAR-D value being the mean; for
types 3/5/7 the distribution goes on the **rate** (stated assumption,
docs/saphire-import.md). Built from the published layouts
(NUREG/CR-6952 Vol. 7 App. B), **never run against a real SAPHIRE
export** — say so wherever it is described.

### Import a RiskSpectrum model and cross-check it (docs/riskspectrum-import.md)
```bash
python ci/extract_riskspectrum_sql.py my-mapping.yaml rs-export.json   # or Macro/Excel -> CSV dir
python ci/import_riskspectrum.py rs-export.json converted --metric CDF=CD [--mgl-to-alpha]
python ci/validate.py converted schema/psa-model.schema.json
python ci/quantify.py converted converted.json
python ci/crosscheck_rs.py converted rs-results/ --results converted.json
python ci/test_import_riskspectrum.py     # unit + demo round trip (needs the engine)
```
Refuses logic-changing constructs (exchange events, BC-forced basic events,
initiator fault trees, >8-member/UPM/MGL groups) unless --allow-unsupported;
every approximation lands in converted/conversion-log.md. Same ID grammar
as import_mef.py; originals kept in `external_ids`.

### Visualization
```bash
python ci/quantify.py model results.json   # optional, adds frequencies to viewer
python viz/build_viz.py model psa-viewer.html --results results.json
open psa-viewer.html
python ci/canopy.py delta --viewer psa-viewer.html   # changes vs HEAD painted on the trees
python ci/test_viz_diff.py                           # the diff data, exhaustively
python ci/test_viz_page.py [--require]               # the page in headless Chromium (Playwright; skips without it unless --require)
```

### Rust engine tests and benchmark
```bash
cargo test --release --manifest-path engine/Cargo.toml
cargo run --release --manifest-path engine/Cargo.toml --example bench
```

## Architecture

### Data flow
```
YAML model/ ──validate.py──> ok/fail
     |
     └──canopy (Rust)──> results JSON ──compare.py──> risk-delta markdown
                              |
                              └──build_viz.py──> psa-viewer.html (artifact)
```

### Model layer (`model/`)
YAML source of truth. Everything is a **mapping keyed by stable, prefixed ID** — never a positional list. This makes git diffs meaningful (one added entity = one diff hunk).

ID namespace prefixes enforced by CI:
- `BE-` basic events, `GT-` gates, `FT-` fault trees, `ET-` event trees
- `FE-` functional events, `IE-` initiating events, `HE-` house events
- `PAR-` parameters, `CCF-` CCF groups

Key design constraints:
- No YAML anchors/aliases (they make diffs lie). Reuse via `{param: PAR-...}` references.
- Every physical quantity has a `unit` field; every number has `source` + `justification`.
- Gate formulas are structured (`{or: [A, B]}`), not strings — no expression parser.
- Single-operand `and`/`or` is rejected by schema; a pass-through gate is a bare ID.
- Event trees use flat sequence tables (not nested branches) for diffability.
- House events are runtime configuration (`--house HE-ID=true`), never committed state.
- `templates/` (outside `model/`) is an authoring aid only (FR-41):
  `python ci/canopy.py expand` writes basic-event files carrying a
  GENERATED header; they are committed and reviewed literally, and CI
  (`expand --check`) fails if they drift. Never hand-edit a generated
  file; edit the template and expand. The engine never reads templates.
- File layout is a team convention, not a format rule: files hold 1..N entities,
  the loader merges one global ID space, entities move between files with zero
  semantic diff. Loader requires `parameters.yaml`, `house-events.yaml`,
  `basic-events/`, `fault-trees/` to exist even if minimal.

### Validation layer (`ci/validate.py`)
Single-pass Python script: strict YAML parse (duplicate-key detection) → JSON Schema → file-index lint (no silently ignored files; `includes` = files loaded) → reference linter (dangling IDs, gate cycles, CCF membership + alpha-sum, sequence path completeness, partition = exact cover of FE outcomes, transfer cycles) → unit rules (FR-25) → orphan warnings. Exit 0 = clean. Regression suite: `ci/test_validate.py` (58 mutation cases + partition lint vs brute force; runs in the CI validate job). `model.yaml` has no JSON Schema: its keys are checked in `validate.py` (`MANIFEST_KEYS`, V&V D-22) — add a key there when the manifest format grows.

### Quantification engine (`engine/src/`)
Rust BDD engine. Key files:
- `bdd.rs` — core ROBDD: flat node arena (`Vec<Node>` of 12-byte `(var,low,high)` triples with `u32` indices), hash consing unique table, apply cache, `minsol` (Rauzy minimal solutions), `enumerate_paths`, `probability`, `birnbaum`.
- `model.rs` — YAML loader: merges all indexed files into one ID space, resolves `{param: ...}` references, expands CCF groups (alpha-factor and beta-factor models per NUREG/CR-5485). Keeps each basic event's probability recipe so `Sampler` can recompute it from sampled inputs.
- `uncertainty.rs` — distributions, keyed counter-based uniforms, inverse-CDF sampling (AS 241, incomplete gamma/beta inversion), summary statistics.
- `main.rs` — CLI + `Compiler` struct that walks formulas and builds BDD nodes, then drives fault-tree and event-tree quantification.

Variable ordering is DFS discovery order from the top gate by default; `--order rdfs` (static, FR-33) and `--reorder` (dynamic sifting, FR-35) are opt-in alternatives — see `docs/limitations.md`. The engine tracks coherence: `NOT`/`XOR` gates set `coherent = false`, which suppresses `minsol` (minimal cut sets require coherent logic) — on BOTH the fault-tree and event-tree paths.

### CI pipeline (`.github/workflows/psa.yml`)
Four jobs: `validate` (schema + lint), `toolchains` (Rust 1.75 vs stable bit identity), `aralia` (42 industrial trees vs committed SCRAM references: exact in both static orders, with `--reorder`, and SCRAM's value inside the truncated bounds), and `quantify` (build engine → unit and tooling tests → property harness → quantify head → quantify base via `git worktree` → post risk-delta as PR comment, updating in place on re-push). Comparison is **reporting, not gating**: `compare.py` always exits 0; acceptability of a ΔCDF is the reviewer's judgment.

### Cross-verification tools (`ci/`)
- `export_mef.py` / `import_mef.py` — Open-PSA MEF XML round-trip (`export_mef.py --uncertainty`: distributions as MEF deviates, FR-53; tests `test_export_mef.py`); `scram_suite_regression.py` — importer + engine vs SCRAM's published test values
- `crosscheck_scram.py` — compare engine results against SCRAM (independent BDD engine): sequences,
  prime implicants, transfers through MEF links, Monte Carlo means vs the exact oracle (FR-55);
  on demand: `gh workflow run crosscheck.yml -f cases=100 -f aralia=false`
- `property_test.py` — randomized model generation + Python truth-table oracle; checks exact probability, cut sets, Birnbaum importance, consequence-level importance (F(x=1)/F(x=0) per end state), partition property (Σ P(sequence) = 1), and CCF expansion end-to-end
- `benchmark_mef.py` — Aralia/MEF benchmark runner
- `import_saphire.py` / `export_saphire.py` — SAPHIRE MAR-D ASCII round trip
  (fault trees and basic events; tests: `test_import_saphire.py`,
  64 checks incl. the fixed-point round trip and 30 refusals)
- `import_riskspectrum.py` / `extract_riskspectrum_sql.py` / `crosscheck_rs.py` —
  RiskSpectrum table export → Canopy model, mapping-driven DB extractor, and
  by-id cross-check against RiskSpectrum results (tests:
  `test_import_riskspectrum.py`, fixtures under `ci/fixtures/`)

## Hard-won knowledge (gotchas that cost real debugging time)

- **BDD construction order matters**: linearly OR-accumulating N subtrees
  causes O(N²) node churn (observed: 40M nodes vs 402k). Combine
  collections with balanced pairwise reduction.
- **GC pinning rule** (FR-27): `Compiler::maybe_gc` runs at the start of
  every gate compilation and RENUMBERS nodes. Any BDD handle held in a
  local across a `compile`/`compile_ref` call must be on `Compiler::pinned`
  (see `fold`, the vote-gate inputs, the event-tree conj/fail_only) and be
  read back afterwards. The harness forces GC at every safe point
  (`--gc-threshold 1`) and requires byte-identical JSON — keep it that way.
- **Event-tree rows share one compiler** (FR-38): a row's coherence
  (cut sets vs prime implicants) is `formula_coherent` over ITS tops, never
  `Compiler::coherent` (which has seen other rows); a `maybe_gc()` opens
  every row (rows with all tops cached reach no other safe point — without
  it a 32-row benchmark peaked at 9.9 GB). `--compile per-row` is the
  reference the harness compares against. A house-value change drops only
  the cached gates whose `gate_house_deps` (transitive, memoized) meet a
  house event whose *effective* value changed (FR-43) — any new way for a
  gate to depend on a house event must be reflected there.
- **Reordering renumbers variables at safe points** (FR-35): with
  `--reorder`, `Compiler::maybe_reorder` runs right after a collection
  and changes BOTH node handles (same roots as GC: `pinned` and
  `gate_cache`) AND variable indices (`be_of_var` / `var_of_be` are
  permuted). Never hold a variable index, a var-ordered list or a BDD
  handle across a `compile`/`compile_ref` call unless it is re-derived
  afterwards. The sifter (`reorder.rs`) must never let hash iteration
  order reach a decision or a node number (`reordering_is_deterministic`).
- **Never recurse over a shared BDD without a memo** (`restrict` was
  exponential: V&V D-14). Cofactors go through `ProbPlan::all_cofactors`
  (one sweep, FR-50; needs the plan's variables in BDD order — map a plan
  to a global numbering only after), `eval_cofactor` being the
  per-variable reference (`--cofactors per-variable`).
  Path-dependent ZBDD recursions (`truncate`, `split_within`) cannot be
  memoized: on a set that did not come out of truncation (a lost set can
  hold 2^60 products in a small ZBDD) they need a step limit (D-24).
- **Capped listings are the most probable** (V&V D-26): `--mcs-limit N`
  must list the N most probable cut sets / prime implicants, so listings
  go through `Bdd::top_paths` / `Zbdd::top_products` (best-first); never
  cap a depth-first enumeration and sort afterwards.
- **Empty-cut-set convention**: a tautological function (e.g. a true house
  event in an OR) has exactly ONE minimal cut set — the empty set. Both the
  fault-tree and event-tree paths must emit it (V&V anomaly log D-2/D-3;
  the harness asserts this).
- **Sequence semantics**: success branches contribute *negated* top gates
  (frequencies are exact even with shared basic events); listed sequence cut
  sets follow the delete-term convention (failure logic only).
- **CCF conventions**: Canopy defaults to the *staggered* alpha-factor
  formula; SCRAM implements *non-staggered*. `testing: non-staggered` on a
  group reproduces SCRAM exactly. Never compare raw-mode CCF results across
  engines without checking the convention. MGL is rejected by design.
- **CCF expansion naming**: combination events are `BE-<GROUP-ID>-<idxs>`
  (e.g. `BE-CCF-ECC-PMP-FTS-1-2`); the property oracle and MEF exporter
  replicate this exactly — keep all three in sync if it ever changes.
- **SCRAM interop**: SCRAM's MEF reader is stricter than the published
  grammar — flat gates only (exporter hoists composites to `GT-AUX-*`),
  no duplicate operands, no degenerate votes (k-of-k, 1-of-n), CCF members
  not re-declared in model-data, no frequency on initiating events (compare
  sequence *probabilities*, ×IE frequency externally). SCRAM report files
  embed full product listings and reach **gigabytes** on large trees —
  always pass `-l 1` (probability is BDD-exact and unaffected).
  SCRAM prints 6 significant digits, Monte Carlo means included: a
  near-deterministic sequence needs that precision in the tolerance, not
  standard errors alone (V&V D-35). Its check that a probability's sampled
  range stays in [0,1] uses rough upper estimates (a beta's is
  1/I_0.99(a,b), >= 1 unless it rounds to 1): count such refusals.
- **Building SCRAM** on modern toolchains needs a one-line boost≥1.73 patch
  (`BOOST_THROW_EXCEPTION_CURRENT_FUNCTION` → `BOOST_CURRENT_FUNCTION`),
  scripted in `.github/workflows/crosscheck.yml`.
- **Uncertainty keys are model IDs**: a quantity's Monte Carlo samples are a
  pure function of (seed, key, iteration), where the key is `PAR-X`,
  `BE-X/<field>`, `BE-X`, `CCF-X/total_probability` or `IE-X`. Renaming an
  ID changes its samples (and nothing else); per-tree runs sum per
  iteration only because of this; never introduce a sequential RNG stream.
- **Point path and sampled path share arithmetic**: failure-model formulas
  live in one function (`fm_value`) and CCF probabilities are
  `coeff × Qt` with the historical operation order; the coefficients come
  from one function (`model.rs::ccf_coefficients`) whether the factors
  are the point ones or a Dirichlet draw (FR-36: keys `CCF-X/alpha_k`,
  one gamma deviate per non-zero factor, normalised). `Sampler::new` checks
  bit-identity at the point inputs on every run — keep it that way.
- **Units are checked, never converted** (FR-25): one rule table in
  `model.rs::unit_problem` and `validate.py::unit_problem` (keep them
  identical; `ci/test_units.py` cross-checks all 168 combinations). The
  engine refuses mixed time bases at load; it does no unit arithmetic.
- **Transfers are followed** when the target tree is in the model: rows
  `SEQ-S>SEQ-T` = conjunction of both paths on one BDD (exact with shared
  events), house overrides accumulated along the chain (later hop wins,
  gate cache dropped on change). Transfer rows are NEVER aggregated —
  followed or not (V&V D-10: they used to count if their end state was
  mapped). A tree without `initiating_event` is transfer-only: refused
  standalone, skipped by quantify.py. MEF export carries a transfer to a tree of the model as an event-tree
  link (FR-54) and refuses per-sequence house overrides (D-33).
- **Consequence importance can be negative / RAW < 1**: exact cofactors
  include success branches, so an event whose failure moves frequency out
  of a group (another end state, an unfollowed transfer) has FV < 0 and
  RAW < 1. On the demo, RPS events have RAW = 0 for CDF (V&V F-4). Not a bug.
- **Never let set/dict iteration order reach output**: Python string
  hashing is per-process, so ties must be broken by content (V&V D-11).
  Resolve symlinks before comparing paths with git's (D-12).
- **Truncation bounds rest on two invariants** (FR-34): every set the
  `Truncator` returns is minimized and truncated, and every cut set of a
  gate contains a retained product or a recorded lost term
  (`Zbdd::product_truncated` returns covering terms, not the dropped
  products). The upper bound is only valid for coherent logic; a product
  is kept iff its ascending-order fold probability is >= cut-off
  (shortcuts use a 1e-9 margin so reassociation never flips a decision).
  FR-46's tighter bound P(R ∪ L≥c) + Σ P(L<c) rests on the same second
  invariant: never drop a lost term from `bounds` without covering it.
- **Every BDD built from cut sets needs a budget** (FR-56, V&V D-36/D-37):
  the union of a few hundred short cut sets can have no small BDD in ANY
  variable order (exponential in the order's cut-width; shared support
  systems make every order wide). The retained-union BDD, the FR-46 union
  and the lost-term filtering (`minimize_within`, `nonsupersets_within`)
  all run within budgets with rigorous fallbacks (Bonferroni lower,
  min-cut upper, unfiltered error sum). Never add an unbudgeted
  ZBDD→BDD conversion or ZBDD set operation on the bounds path; a fallback
  must stay a valid bound, not an estimate.
- **The min-cut upper bound is taken over blocks** (FR-70,
  `Truncator::block_upper`): cut-set indicators are increasing functions
  of independent events, hence associated, so
  P(∪ Gⱼ) ≤ 1 − Π(1 − P(Gⱼ)) holds for ANY partition into blocks —
  singletons give the old bound, one block gives P(R). Blocks grow over
  the "shares an event" graph (index by event; never materialise the
  edges: 8.8M pairs at full scope) to 512 cut sets, each union exact on
  its own BDD within the lower budget but never under 4,096 nodes; a
  block that does not fit is halved, then falls back to min-cut after 8
  attempts. Combine blocks with `min_cut_upper` itself and round outward
  — 1 − Π(1 − P) computed directly loses the leading digits of a small
  result and lands *below* the union (V&V D-38, D-48).
- **Lost terms may be multiplied only by complete operands** (FR-58): a
  lost term of an AND operand (or of a partial product) is multiplied by
  another operand's cut sets only if that operand lost nothing (its
  retained set is all its minimal cut sets) — otherwise the cut sets
  that hold one of ITS lost terms would be left uncovered. Exact lost
  terms are usually far tighter than covering terms but not always
  (one covering term can serve several blocks): never assert
  `error(default) <= error(--lost-budget 0)`.
- **A cut-off is on probability, a relative cut-off on frequency**
  (FR-65): the engine truncates a cut set by its probability given the
  initiating event; "every cut set ≥ R × CDF" therefore needs a different
  cut-off per event tree, R × L / f_t, with L a *lower* bound on the
  metric (an upper bound or an estimate would not guarantee retention).
  `quantify.py::relative_run` owns this; never pass one relative
  cut-off to several trees.
- **Bounds are never values** (FR-42): truncated results carry
  `*_lower_bound`/`*_upper_bound` and no `frequency_per_year` /
  `value_per_year`. Reporting code reads numbers only through
  `ci/bounds.py` (an exact value is [v, v]); printed bounds round
  outward (`fmt_bound`). The exact and truncated ET paths share the
  cut-set listing rule `lists_cut_sets` (no cut sets for `OK` rows, V&V D-20).
- **Model files have one written form** (FR-59, `ci/canonical.py`): after
  ANY edit under `model/`, run `python ci/canopy.py canon --write` (CI
  fails otherwise). Anything that writes a model file goes through
  `canonical.dump` — never `yaml.safe_dump` for a file meant to be
  committed. The order of IDs in a mapping is data and is kept; only the
  fields of schema objects are reordered. Comments belong to the key or
  list item below them (own line) or on their line (trailing).
- **An editor entry point per file kind** (FR-68, `schema/editor/`): a
  new kind of model file, or a renamed `$defs` entry, needs its entry
  point, its glob in `.vscode/settings.json` and its snippet context in
  `ci/test_editor_support.py`, which fails otherwise. The entry points
  carry no `$id` on purpose: a `$id` would make their relative `$ref`
  resolve against that identifier instead of the file. `house-events.yaml`
  Only `model.yaml` has none, its keys being checked in code (D-22).
- **Two models, two template sets** (FR-66): `model/` is the demo fragment
  and `reference/` is the whole generic PWR. Anything that touches the
  format, the writer or the loader has to clear both: `canopy verify`
  validates and canon-checks each, and `ci/test_reference_model.py` runs
  the reference model's own checks (quantification, MEF round trip with
  `--expand-ccf`, SQL round trip, configurations, uncertainty, viewer).
  It stores NO expected number -- a data change must not have to touch a
  test; what catches a numeric regression is the CI risk delta. The
  loss-of-offsite-power variant gates of `reference/fault-trees/ft-loop.yaml`
  are checked to be their originals with the variants substituted, so
  the duplication cannot drift; add a gate to a duplicated tree and you
  add it to both or that check fails.
- **Changing the model format is a versioned act** (FR-62): a change to
  `schema/psa-model.schema.json`, to `validate.MANIFEST_KEYS` /
  `MANIFEST_MODEL_KEYS` or to `canonical.MANIFEST_OBJECTS` makes
  `ci/test_migrate.py` fail until you (1) add
  the new version to `schema_version.VERSIONS`, (2) record its digest in
  `ci/fixtures/schema-versions.json` (`python ci/schema_version.py`
  prints it), (3) register the step from the previous version in
  `migrate.STEPS` — even when old models need no change (an explicit
  no-op step with its reason), (4) update the schema's `$id`/`title`,
  the demo model, the templates and the fixtures that state a version
  (they take `schema_version.CURRENT`, so none should be a literal).
  Never edit a pinned digest to make the test pass. Format 0.2.0 is the
  worked example: one commit, one step, both models migrated with
  `canopy migrate --write`.
- **The SQL projection never guesses** (FR-60, `ci/sql_projection.py`):
  `load` ends by rendering every file from the database and fails unless
  it equals the canonical text — keep that check; a new model construct
  that cannot be flattened must fail there, not round-trip approximately.
  Only mappings with a known field order (`canonical.object_order`) become
  columns; everything else is a JSON column. A new entity type without a
  JSON Schema would need its field order declared by hand, which is why
  every kind of model file now has a definition (V&V D-4, D-45). `dump`
  makes every refusal before its first write.
  The tables' constraints (FR-63) are generated from the JSON Schema and
  must stay a subset of the validator: a column met in several `oneOf`
  branches is constrained only by what all branches agree on
  (`column_checks`), and the harness loads every generated model with
  them on. The only constraints not read from the schema are structural
  (unique IDs, valid JSON, 0/1 booleans, `{param: …}` references).
  Results tables (`r_*`, FR-61, `ci/sql_results.py`) hold the results
  file's numbers as they are — a truncated result's value columns are
  NULL, never a bound (FR-42) — and `dump` never reads them. Python's
  `sqlite3` does not put DDL in its implicit transactions: an
  all-or-nothing load needs `isolation_level=None` and an explicit
  BEGIN/ROLLBACK (V&V D-46).
- **Viewer: never capture the pointer on pointerdown** (V&V D-47): the
  click that follows goes to the capturing element, so no node receives
  it. Capture when a drag has started. Both kinds of diagram are created
  by `cull()` from `scene`, not once (FR-64 fault trees, FR-69 event
  trees): anything that must survive a pan (a selection, a fold) lives in
  state, never on a DOM node; a draw function reads `selected` and
  `dstat()` when it runs; `fit()` uses `scene.bounds`, not `getBBox()`
  (most of the diagram is not in the page). An event-tree item carries
  its own box and the IDs it needs (`etScene`); adding a kind of item
  means giving it a box, a branch in `cullET` and, if it has a colour, a
  mark on the minimap.
- **Python >= 3.12 `sum()` of floats is compensated**, not a left fold: use
  `ci/uncertainty.py::fold_sum` wherever a result must match the engine
  bit for bit (V&V anomaly D-8).
- **Loaders scan fixed paths, not `includes`**: engine and Python read
  top-level `*.yaml` of the entity dirs; Rust `read_dir` sees dotfiles,
  Python `glob` does not. The file-index lint (V&V D-9) is what keeps
  `includes` honest and forbids files that would be silently skipped.
- **Subprocess diagnostics**: when a tool invokes another as subprocess,
  surface stderr in failure messages, not just stdout (an empty error
  message once hid a `ModuleNotFoundError` in CI for a full run).

## Roadmap (agreed priorities, see docs/limitations.md)

1. ~~Uncertainty propagation~~ — done (FR-20–FR-23); ~~LHS~~ (FR-28),
   ~~importance under uncertainty~~ (FR-29 per event tree, FR-37
   model-wide via quantify.py --importance-uncertainty K),
   ~~CCF-factor uncertainty~~ (FR-36, Dirichlet) — done, and shown in the
   PR comment (compare.py, CI runs --importance-uncertainty 10).
   ~~BDD-exact consequence-level importance~~ — done (FR-24);
   ~~partition lint~~ — done; ~~transfers followed~~ — done (FR-11);
   ~~dimensional checks~~ — done (FR-25); ~~single `canopy` CLI~~ — done
   (FR-26).
2. ~~Dynamic variable reordering (sifting)~~ — done, opt-in `--reorder`
   (FR-35): arena geo-mean 0.47x on Aralia, never larger, ~7x slower;
   stalls on das9701 (rdfs is better there); does not crack nus9601.
   Remaining: lower-bound pruning / group sifting, reordering inside a
   single exploding gate (only at safe points today), automatic choice.
3. ~~BDD garbage collection~~ — done (FR-27): mark-and-compact at gate safe
   points + gate release by reference count. ~~Shared manager across
   event-tree sequences~~ — done (FR-38, `--compile shared` default; modest
   gain where cut sets and importance dominate); ~~invalidate only house-dependent
   gates~~ — done (FR-43); ~~share across event trees~~ — done on request
   (FR-44, `ET-A,ET-B` / `quantify.py --one-process`; not default: later
   trees agree to rounding); ~~the same selective reuse in the truncated
   path~~ — done (FR-49, memo keyed by a gate's house values). Reusing
   row conjunctions: measured, no gain (the apply cache already serves
   them; V&V F-9) — not a lever; the 32-row benchmark's time is cut sets
   and importance.
4. ~~Prime implicants~~ — done for fault trees and event-tree sequences
   (FR-30, ZBDD, truncated by order); remaining: cost on das9701-size trees.
   ~~Truncated quantification with bounds~~ — done for coherent fault
   trees (FR-34) and event trees (FR-39: P(seq) = P(F) − P(F ∧ S), both
   coherent), ~~through quantify.py, reports and viewer~~ (FR-42,
   `--truncated`, bounds shown outward, partition checked on bounds);
   ~~tighter upper bounds~~ (FR-46: union of retained cut sets and lost
   terms on a budgeted BDD; nus9601 still not narrowed); ~~relative
   cut-off~~ for fault trees (FR-47, `--truncated-relative R`);
   ~~relative cut-off for event trees~~ (FR-65, in quantify.py: per-tree
   cut-off R × L / f_t); ~~narrower bounds on the retained union~~ —
   done (FR-70, min-cut over blocks: full-scope width 6.6% → 4.5%, what
   remains is the error bound; components and Hunter–Worsley measured and
   rejected, see V&V §5.11); remaining: automatic
   exact/truncated selection (an open decision), a per-tree
   exact/truncated mix.
5. ~~SAPHIRE fault-tree import~~ — done (FR-71, MAR-D in and out, round
   trip a fixed point; event trees, sequences and end states refused, not
   dropped; never run against a real export). CAFTA: not started.
   ~~MEF event-tree/CCF import~~ — done (FR-51: split fractions, named
   branches, links, scoping, expressions; SCRAM suite regression);
   ~~distributions as uncertainty~~ — done (FR-52); remaining:
   components, MGL/phi groups, normal/histogram distributions, GLM/
   Weibull/periodic-test models, instructions (set-house-event, rules). ~~Component templating~~ — done as an
   authoring aid (FR-41, option D: templates/ expand into committed,
   literally reviewed model files; CI checks); remaining: templates for
   gates/modules, CCF groups.
6. ~~Viewer base-vs-head visual diff~~ — done (FR-40: `build_viz.py
   --base`, `canopy delta --viewer`, CI artifact on PRs); ~~partition
   check as a CI lint~~ — done (validator); ~~diffing CCF groups and
   parameters as entities~~ — done (FR-45); ~~named configurations as
   diff entities~~ — done (FR-48). ~~Viewport culling / minimap~~ — done
   for fault trees (FR-64) and for event trees (FR-69), both
   browser-tested in CI (4,096-sequence tree: 552 elements in the page);
   remaining: a layout that does not unfold repeated subtrees, grouping
   or folding sequences by end state, branch lines on the minimap.