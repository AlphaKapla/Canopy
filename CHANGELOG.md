# Changelog

Each release is a git tag; the verification and validation evidence for
it is `docs/verification-validation.md` at that tag (requirement IDs
FR-*/NFR-* and anomaly IDs D-*/F-* below refer to that report).

## Unreleased

- SAPHIRE fault trees import and export (FR-71). `ci/import_saphire.py`
  reads a MAR-D export's `.FTL`, `.BEI`, `.BED`, `.GTD`, `.FTD` and
  `.FAD`; calculation types 1, 3, 5 and 7 land on the Canopy failure
  models with the same closed forms, T and F on house events, and the
  uncertainty codes L, B, G and U on lognormal, beta, gamma and uniform
  with the parameters MAR-D's single value implies. Every other MAR-D
  file — event trees, sequences, end states, change sets, recovery
  rules — refuses the import by name rather than being dropped.
  `ci/export_saphire.py` writes the six files back, and the round trip is
  a fixed point after one cycle. Built from the published layouts and
  tested on fixtures written from them: no file has come out of SAPHIRE
  yet, and `docs/saphire-import.md` says so.

- Narrower truncated bounds at full scope (FR-70). The upper bound on the
  retained cut-set union is now the min-cut bound over *blocks* of cut
  sets whose own unions are computed exactly, instead of over single cut
  sets: association makes it valid for any partition, and blocks
  internalise the overlap between cut sets that share events, which the
  old bound ignored. On the synthetic full-scope benchmark (40,000 basic
  events, cut-off 1e-8) the bracket on that union goes from 2.8% to 0.7%
  and the total width from 6.6% to 4.5%, for about a quarter more time;
  what remains is the truncation error itself. Exact results are
  untouched.

- Event trees are culled to the viewport like fault trees (FR-69). The
  viewer lays the tree out whole from its sequence table and puts only
  the chips, branch points, headers and branch lines that meet the
  viewport in the page, so a tree of thousands of sequences opens as
  quickly as a small one; below 30% zoom a sequence is a plain rectangle
  in its end state's colour, the minimap paints every sequence and what
  changed, and a tree too tall to show whole at a legible scale opens at
  its head. Checked in headless Chromium on a generated tree of 4,096
  sequences over 12 functional events: 552 elements in the page for
  8,204 items.

- **Model format 0.2.0.** House events and common-cause groups are now
  schema-defined file kinds, so an unknown field in either is an error
  instead of being ignored. Before this, `colour: red` in a house event
  or a CCF group passed both the validator and the engine with exit 0 —
  which means a misspelling such as `defualt: true` was silently
  dropped and the model quantified in the wrong configuration (V&V D-4).
  Nothing in a model file needs changing: run `python ci/canopy.py
  migrate --write`, which sets `schema_version` and reports what the new
  version reads more strictly. This is the first version published
  through the migration machinery of FR-62, and it also gives the editor
  its last two file kinds and removes the hand-declared field orders from
  `ci/canonical.py` (D-45).

- Editor support for authoring (FR-68): a JSON Schema entry point per
  file kind under `schema/editor/`, globs in `.vscode/settings.json`, 14
  snippets in `.vscode/canopy.code-snippets` and the recommended
  extensions, so a model file is checked as it is typed and the entities
  an author writes most come out with their `provenance` block already
  in place. `docs/editor.md` says what the editor checks and what only
  `ci/validate.py` can. `house-events.yaml` and `ccf-groups.yaml` get
  snippets but no live validation: the format defines no schema for them
  (V&V F-12).

- Reference model: every quantity that the Monte Carlo samples now has a
  distribution, and the ones that are observed fractions rather than
  rates carry a beta rather than a lognormal (the two test-and-maintenance
  unavailabilities, and the ATWS reactivity-conditions factor, which had
  no distribution at all and was therefore sampled as certain). Every
  alpha-factor common-cause group gained a Dirichlet on its factors.
  Point values are unchanged; the uncertainty bands move. The edit was
  made in the SQL working copy and written back with `canopy sql dump`.

- A documentation site (FR-67): `canopy site OUT --revision v0.3.0`
  (`ci/build_site.py`) renders every document of the repository to HTML,
  rewrites the links between them, and builds the model viewer for the
  demo and the reference model beside them. A new workflow,
  `.github/workflows/pages.yml`, publishes it to GitHub Pages on every
  `v*` tag, so a tag has a readable address: the docs as they were, and
  the model as it quantified, at that revision. **Pages has to be
  switched to "GitHub Actions" once in Settings → Pages** before the
  deploy step can succeed; the build step runs either way.
- The risk-delta comment now links to the run's `quantification-results`
  artifact, which holds the diff viewer with the pull request's changes
  painted on the trees.

- A reference model (FR-66): `reference/`, a complete generic PWR Level 1
  internal-events PSA — 7 initiating events, 8 event trees, 24 fault
  trees, 115 basic events, 11 common-cause groups, 4 human failure
  events, 2 risk metrics, 5 configurations — beside the demo fragment in
  `model/`. It validates with no warning and quantifies exactly in under
  a second (CDF about 7.4e-6 /yr on illustrative generic data; read
  `reference/README.md` before using any number from it).
  `ci/test_reference_model.py` checks its invariants on every PR: exact
  quantification, metric totals re-summed, an MEF round trip to 1e-12,
  an SQL round trip byte for byte, the configurations, uncertainty, the
  viewer, and that the duplicated loss-of-offsite-power gates stay in
  step with their originals. No expected number is stored.
  `docs/reference-model.md` says what it is and is not evidence of.

- SQL working copy of a model (FR-60): `canopy sql load | dump | path`
  (`ci/sql_projection.py`). `load` projects the model into an SQLite
  database under the git-ignored `.canopy/cache/<commit>/` — one row per
  entity, columns generated from the JSON Schema, formulas and paths as
  JSON — and `dump` writes it back through the canonical writer, so a
  query or a bulk `UPDATE` made in SQL returns as an ordinary git diff.
  `load` fails unless every file would come back byte for byte; `dump`
  refuses to touch generated files or files edited since the load. CI
  fails if a database is ever committed. Not in this step: constraints
  mirroring the validator, quantification results in the same database.
- Relative cut-off for event trees (FR-65): `canopy quantify
  --truncated-relative R [--relative-to METRIC]` (`ci/quantify.py`)
  retains every minimal cut set whose frequency is at least R × the risk
  metric, across all event trees: each tree is truncated at R × L / f_t,
  L a lower bound on the metric from an estimation pass, f_t the tree's
  initiating frequency. No engine change. Not with `--one-process` or
  `--configurations`.
- Viewer: large fault trees (FR-64). A tree is laid out whole but only
  the nodes that meet the viewport are in the page; zoomed out, nodes
  become plain rectangles; a minimap shows the whole diagram, what
  changed (in diff mode) and the part in view, and moves the view on
  click or drag. A large tree opens at its top gate at a readable scale.
  Past 20,000 node instances, subtrees already drawn elsewhere start
  folded. On a 1,900-event, 1,000-gate tree the page holds under 200
  elements where it held 66,000.
- Viewer fix (D-47): clicking a node did nothing in Chromium — the
  diagram captured the pointer on press, so the click went to the
  diagram itself. Selection and double-click folding work again. Found by
  the first browser test of the page (`ci/test_viz_page.py`, now in CI).
- Constraints in the SQL working copy (FR-63). `canopy sql load` now
  builds tables that carry the JSON Schema's rules as SQLite constraints
  (enumerations, numeric bounds, text lengths, ID patterns, valid JSON,
  unique IDs, and references held in a column as deferred foreign keys),
  each named after its rule, so a wrong `UPDATE` fails where it is typed.
  `canopy sql check` runs the foreign-key check and the full validator
  on the model in the database without writing a file. A model that
  breaks a constraint is refused at `load` unless `--no-constraints`.
- The format version has teeth (FR-62). The validator now refuses a
  model whose `schema_version` is not the current one (`0.1.0`), missing
  or unquoted. `canopy migrate [--write] [--to V] [--list]`
  (`ci/migrate.py`) brings an older model forward one published step at
  a time, through the canonical writer, validating the result before
  writing. The format is pinned (`ci/fixtures/schema-versions.json`): CI
  fails if the JSON Schema or the manifest's keys change without a new
  version and its migration. One version exists, so no step yet.
  **Models that state another version (or none) now fail validation.**
- Results beside the model in the SQL working copy (FR-61):
  `canopy sql results head.json` loads a `quantify.py` results file into
  `r_*` tables — sequences, metrics and their totals, end states, cut
  sets with one row per event, importance per tree and model-wide,
  uncertainty summaries — joinable to the model's tables. Numbers are the
  file's, unrounded; truncated runs carry bounds and NULL values. The
  load is one transaction and is refused for results that name event
  trees or sequences the model does not have.
- The canonical form now fixes the field order of house events and CCF
  groups too (D-45: they have no JSON Schema, so their fields were kept
  as written). Layout only; `house-events.yaml` and `ccf-groups.yaml`
  lose one blank line each.

- Canonical form for model files (FR-59): `canopy canon --check | --write`
  (`ci/canonical.py`). A model file is now a function of its data and its
  comments — fixed key order from the schema, one notation for numbers,
  one quoting rule, one layout — so diffs never show style. Comments stay
  with the key or list item they annotate. The demo model is rewritten in
  canonical form (layout only: its quantification is byte-identical) and
  CI checks it on every PR. `canopy expand`, the MEF importer and the
  RiskSpectrum importer write through the same code. First step of the
  v0.4 SQL projection, which writes YAML back through it.

- Truncated bounds several times narrower at full scope (FR-58). The
  error bound keeps the dropped products themselves, within a node
  budget (`--lost-budget N`, default 8,388,608; 0 = covering terms only,
  as before), and multiplies lost terms through AND gates by the operands
  whose cut sets are all known and few — an initiator multiplies every
  lost term of its mitigation. The Bonferroni lower bound runs over up to
  1,000,000 retained cut sets instead of 20,000, its pair sum visiting
  only the pairs that share an event. On the synthetic PSA-shaped
  benchmark at cut-off 1e-8 the relative width goes from 0.19–0.67 to
  0.026–0.16, and at full scope (about 40,000 basic events) from
  0.37–0.47 to 0.062–0.084, in 44–50 s (was 70–77 s) and under 2.7 GB
  (was 2 GB). The retained cut sets do not change. Still rigorous: the
  property harness checks the error bound against the lost cut sets'
  exact union on every run.

Fixes from a code review of the engine and validator (V&V D-39 to D-43):

- Fixed: a basic event listed in two CCF groups (or twice in one) passed
  validation and gave a top probability that changed from run to run;
  both are now refused by the validator and the engine, and groups are
  expanded in ID order (D-39).
- Fixed: a vote gate with k above its number of inputs passed validation
  and was quantified as a gate that never fails; refused by both (D-39).
- Fixed: periodic-test unavailability lost precision at small rate ×
  interval (1% at 1e-7, negative at 1e-10); it is now summed from its
  series, and 1 − e^(−λt) uses expm1. Probabilities of `rate-mission` and
  `rate-periodic-test` events change in their last digits. The formulas'
  Python copies are one module, `ci/failure_models.py`, equal to the
  engine bit for bit (D-40).
- Fixed: compiling a k-of-n vote gate took time exponential in n (D-41).
- The validator applies the engine's CCF rules (MGL, model and testing
  names, group size, alpha-sum tolerance 1e-3), so a model it accepts is
  not refused by the engine for them (D-42).
- Fixed: the text report named a Bonferroni lower bound "the most
  probable cut set alone" (D-43).

- CI runs every workflow on a fixed runner image, `ubuntu-24.04`, rather
  than `ubuntu-latest`, so GitHub's image migrations cannot change the
  evidence unnoticed (V&V F-11).

## v0.3.0 — engine at scale

An engine fit for plant-scale models and long-lived processes, and
certified bounds where no exact method fits: garbage collection, one
compiler per event tree with selective invalidation, static and dynamic
variable ordering, prime implicants, truncated quantification with
rigorous bounds for fault and event trees (absolute and relative
cut-offs, tightened upper bounds, budgets that keep the bounds within
memory), and the roadmap's exit tests — Aralia 42/43 against SCRAM
inside a 4 GiB cap, and truncated bounds on synthetic full-scope models
(about 40,000 basic events and 21,000 gates). Also in this release: MEF
import and export of event trees, CCF groups, distributions and
transfers, cross-checked against SCRAM's own test suite; templates as an
authoring aid; the viewer's base-versus-head diff; report appendices;
named configurations; importance and CCF factors under uncertainty.
Entries below are in the order they landed, newest first.

- Synthetic full-scope benchmark (FR-57, the v0.3 exit test):
  `ci/generate_fault_tree.py` writes seeded coherent fault trees as MEF —
  `--structure psa` (components, trains, front-line and support systems
  with common-cause events, sequences under an OR top; 40,000 basic events
  give about 21,000 gates) or `--structure random` (published engine
  benchmark parameters) — and `ci/benchmark_synthetic.py` gates on every
  truncated run completing and on the exact P(top) lying within the bounds
  wherever the exact BDD completes. `psa` at 1,000 / 5,000 / ~40,000
  events × 3 seeds, cut-off 1e-8: 9 of 9 truncated runs completed (full
  scope in 70–77 s, under 2 GB), exact within the bounds 3 of 3; the exact
  BDD fails from 5,000 events. The bounds are rigorous but wide (relative
  width 0.19–0.67). `random` is reported, not gated (V&V F-10).
- Truncated bounds within memory (FR-56, `--lower-budget N`, default
  4,194,304 nodes; 0 = unlimited): the retained union's BDD, its apply
  cache and the filtering of the lost terms run within budgets. When the
  union does not fit, the lower bound is the best of the exact union of the
  most probable retained cut sets that fit (`partial`), the degree-2
  Bonferroni bound over the 20,000 most probable (`bonferroni`) and the
  most probable alone (`single`), all reported as `lower_bound_candidates`;
  the retained union is bounded above by the min-cut upper bound. JSON adds
  `lower_bound_method`, `lower_bound_split`, `cut_sets_outside_lower_bound`,
  `truncation_error_filtered`. Results are byte-identical wherever the union
  and the filtering fit.
- Fixed: truncated quantification aborted on PSA-shaped trees of 5,000
  basic events and more — the retained union's BDD had no budget, and a
  union of short cut sets that cross-link events has no small BDD in any
  order (V&V D-36); at full scope the lost-term filtering's cache did the
  same (D-37). Truncation was added after v0.2.0: no release affected.

- SCRAM cross-check of transfers and Monte Carlo (FR-55, on demand):
  each generated case's transfer variant through a MEF link and its
  uncertainty variant with distributions; 68 transfer variants (494
  sequences) agree with SCRAM and SCRAM's Monte Carlo means of 440
  sequences lie within tolerance of the exact expectations. The
  cross-check workflow can skip the Aralia benchmark (`-f aralia=false`).
- MEF export of transfers (FR-54): a transfer to an event tree of the
  model is written as a MEF event-tree link and imports back as the same
  transfer; the property harness round-trips every transfer variant
  (48 at the CI seed, 310 rows, 119 followed).
- Fixed: the MEF importer refused an event tree without forks, which
  Canopy supports and exports itself (a tree whose only row bypasses every
  function); it now imports as one row with an empty path (V&V D-34).
- Fixed: the MEF exporter dropped per-sequence house-event overrides
  without a warning, so the exported row was quantified under the
  defaults; such a model is now refused (V&V D-33).
- MEF export of distributions (FR-53): `export_mef.py --uncertainty`
  writes Canopy's distributions as MEF deviates (a distribution parameter
  as a shared `<define-parameter>`, rate-mission as `<exponential>`, CCF
  totals in their group or as coefficient x total when pre-expanded) and
  refuses what MEF cannot carry; the property harness round-trips every
  representable uncertainty variant with identical distributions.
- Fixed: a beta-factor group of three or more members was exported at
  factor level 2, which MEF and SCRAM reject; it is now the group size
  (V&V D-32).
- MEF import of distributions and exponential failure models (FR-52):
  lognormal (either form, any confidence level), gamma, beta and uniform
  deviates as Canopy uncertainty blocks at their means, a distribution
  parameter as a shared Canopy parameter, `<exponential>` as rate-mission
  over `--mission-time HOURS`. SmallTree and BSCU agree with SCRAM's
  published P(top), Monte Carlo mean and standard deviation, and cut sets.
- Fixed: `validate.py` crashed with a traceback on a missing model
  directory or schema; it now reports the error (V&V D-30).
- Fixed: a CCF group with factors or a total probability outside [0,1]
  validated and quantified to impossible results (alpha factors 1.05 and
  -0.05 summing to 1 gave a negative P(top) on the demo; a total of 1.5
  gave P(top) = 2.11); the engine and the validator now refuse them
  (V&V D-29).
- MEF import as SCRAM reads it (FR-51): several files as one model,
  private names and scoped references, parameters and arithmetic
  (evaluated to numbers), split-fraction event trees
  (`<collect-expression>`), named branches, a functional event collecting
  different formulas by branch, event-tree links as transfers; CCF groups
  inside fault trees. `ci/scram_suite_regression.py` (CI, every push)
  checks it against every value SCRAM's own tests publish for the inputs
  Canopy imports (22 fault trees, 13 event-tree end states, all agree)
  and against all 295 bundled inputs (each imports or is refused).
- Fixed: two event trees with a same-named functional event collecting a
  non-gate formula shared one generated gate, so one tree silently used
  the other's formula (V&V D-28); the importer crashed on a house event
  without `<constant>` and on files without a fault tree (V&V D-27).
- Fixed: when a tree or sequence had more minimal cut sets than
  `--mcs-limit` (default 1000), the listed ones were the first found in
  BDD order, not the most probable (Aralia baobab2 listed none of its 395
  most probable); capped listings are now the N most probable, by an
  exact best-first search (V&V D-26). Probabilities were never affected.
- Importance cofactors (fault-tree Birnbaum, consequence importance) in
  one sweep of each plan instead of two passes per variable: edfpa14q
  with Birnbaum 2.06 s -> 0.30 s, the 32-row benchmark tree with
  importance 24.5 s -> 9.2 s; `--cofactors per-variable` keeps the
  reference method (FR-50).
- Truncated event trees reuse a gate's truncated sets across rows whose
  house-event overrides agree on the house events it reaches (memo keyed
  by those values instead of the whole configuration) (FR-49).
- Viewer diff mode reports named configurations (label, house-event and
  parameter overrides) as entities (FR-48).
- Relative truncation cut-off for fault trees: `--truncated-relative R`
  retains every minimal cut set with P >= R x P(top), the absolute
  cut-off R x L taken from a lower bound L on P(top) by an estimation
  pass (FR-47).
- Fixed: FR-46's tightened bound could make `--truncated` run
  indefinitely on a lost set with astronomically many products (das9209
  at 1e-20); the split is now step-limited (V&V D-24).
- Tighter truncation upper bounds: the retained cut sets' union with the
  lost terms, computed exactly on a BDD within `--upper-budget N` nodes
  (default 1,048,576; 0 = the previous sum bound), the remaining lost
  terms summed; `upper_bound_method` reports how each bound was obtained
  (FR-46). nus9601's interval is not narrowed.
- Viewer diff mode reports parameters and CCF groups as entities (value,
  uncertainty, factors, members, ... changed/added/removed), with a
  parameter's users and an event's parameters and CCF group as links
  (FR-45).
- Several event trees in one engine process: target `ET-A,ET-B,...`
  (with `--json`) loads the model once and shares one compiler, so fault
  trees used by several event trees are compiled once;
  `quantify.py --one-process` uses it (opt-in: later trees agree with
  their standalone results to rounding) (FR-44).
- Fixed: unknown keys in `model.yaml` (e.g. `configurations` misplaced
  under `model:`) were silently ignored; the validator now rejects them
  (V&V D-22).
- House-event changes between event-tree rows recompile only the gates
  that reach a changed house event (transitively); other cached gates are
  kept (FR-43). `--gc-stats` reports gates compiled, dropped and kept.
- Truncated results through the pipeline: `quantify.py --truncated
  CUTOFF [--order-limit K]` (also `canopy quantify` / `canopy delta`)
  quantifies every event tree and configuration by truncated cut sets and
  checks the partition on the bounds; the delta report, consequence
  report, appendix and viewer show bounds `[lower, upper]` (printed
  outward) and changes as rigorous intervals (FR-42). The engine's
  truncated event-tree JSON gains per-row probability bounds, `partition`
  and `followed` bounds.
- Fixed: the truncated event-tree path listed the empty cut set for an
  `OK` row, which the exact path never lists (V&V D-20); the viewer's
  header showed the first event tree's metric instead of the model-wide
  total on multi-tree models (V&V D-21).
- Templates as an authoring aid: `templates/` component types and
  instance files, `canopy expand` writes the model's basic-event files
  (committed, GENERATED header), `canopy expand --check` in CI fails on
  drift; the demo's pump files are now generated (engine outputs
  byte-identical) (FR-41).
- The PR comment shows importance under uncertainty: per metric, the
  top-10 events whose FV distribution moved, base -> head (CI quantifies
  both sides with `--importance-uncertainty 10`).
- Viewer diff mode: `build_viz.py --base BASE [--base-results]` and
  `canopy delta --viewer` paint added/removed/changed entities, frequency
  and metric changes onto the trees; CI uploads it on every pull request
  (FR-40).
- Truncated quantification of event trees: `--truncated CUTOFF` on an ET
  gives certified bounds on every sequence frequency and metric, from
  P(seq) = P(F) − P(F ∧ S) with both coherent sides truncated (FR-39).
- One compiler per event tree (`--compile shared`, default; `per-row`
  keeps the old behaviour): functional-event tops compiled once per house
  configuration and cached across rows, a GC safe point per row,
  per-row coherence decided from the model (FR-38).
- Model-wide importance under uncertainty: `quantify.py --samples N
  --importance-uncertainty K` selects each metric's model-wide top K by
  exact FV, samples every tree with the engine's new `--importance-events
  LIST` (per-iteration draws of F(x=1), F(x=0)) and combines them per
  iteration (`ci/importance.py`); shown by quantify.py and the consequence
  report (FR-37).
- Uncertainty on CCF factors: `factor_uncertainty: {distribution:
  dirichlet, concentration: N}` on a group — a Dirichlet on the alphas
  (a Beta on β) with the point factors as means, sampled through keyed
  gammas `CCF-X/alpha_k`; validator rules; appendix shows it (FR-36).
- Dynamic variable reordering, `--reorder` (`--reorder-threshold N`):
  Rudell sifting with CUDD's growth bound and interaction matrix, run at
  garbage-collection safe points in a separate reference-counted manager,
  functions rebuilt with index = new level; results to rounding,
  reproducible bit for bit (FR-35). Aralia: 42/42 agree, arena geometric
  mean 0.47x (edf9202 1.7M -> 9k nodes), about 7x slower; CI runs it.
- Fixed D-17: `--order rdfs` on event trees numbered variables in hash
  order, so repeated runs could differ in the last bits (never in a
  release); the harness now checks byte-identical reruns of every
  non-default variant.
- Truncated quantification for coherent fault trees, `--truncated CUTOFF`
  (with `--order-limit K`): exactly the minimal cut sets above the
  cut-off, built bottom-up with truncation inside the ZBDD product, and
  rigorous bounds on P(top) — lower: exact probability of their union;
  upper: plus the union bound over the dropped products not covered by a
  retained cut set (FR-34). CI checks SCRAM's exact P(top) lies within
  the bounds on every coherent Aralia tree.
- BDD garbage collection: mark and compact at gate-compilation safe points,
  gate BDDs released after their last reference; invisible in every output
  (FR-27). Aralia das9701 peak memory 5.2 GB → 2.1 GB.
- Fixed D-14: fault-tree Birnbaum importance was exponential on shared
  BDDs (Aralia baobab1 never finished); now linear per variable.
- Latin hypercube sampling, `--sampling lhs` (FR-28).
- Importance under uncertainty, `--importance-uncertainty K`: per event
  tree, distributions of FV, RAW, RRW, Birnbaum for each metric's K
  highest-FV events (FR-29).
- `--order rdfs`: reverse-DFS static variable order, results order-
  invariant (harness order stage; Aralia against SCRAM in both orders)
  (FR-33).
- Report appendices generated from the model and the engine's results,
  `ci/appendix.py` / `canopy appendix`; uploaded by CI per commit (FR-32).
- CI job `aralia`: the 42 Aralia trees quantified on every push against
  committed SCRAM reference values (gating), with time/nodes/memory in
  the job summary.
- Named configurations quantified: `quantify.py --configurations`
  (house-event and parameter overrides, point values), engine `--param`,
  PR comment section; validator lint (FR-31).
- MEF import of alpha/beta CCF groups and event trees (complementary
  forks); untyped `<event>` references resolved; IDs that already follow
  the grammar are kept (FR-15).
- Fixed D-15: a beta-factor group with `testing: non-staggered` used the
  non-staggered alpha formula; beta groups now ignore `testing`.
- Prime implicants for non-coherent fault trees and event-tree sequences,
  `--prime-implicants`, with `--order-limit K` (truncated construction);
  ZBDD-based (FR-30); `quantify.py --prime-implicants`; pooled by the
  consequence report.
- SCRAM cross-check extended to importance (Birnbaum vs MIF, RAW) on the
  Aralia suite; `import_mef.py` records original names in `external_ids`.

## v0.2.0 — the complete analyst's table

Every number a reviewer expects from an incumbent code, on the exact BDD
path, with the V&V evidence extended for each.

**Quantification**
- Monte Carlo uncertainty propagation with state-of-knowledge correlation:
  keyed, bit-for-bit reproducible random numbers; lognormal, beta, gamma,
  uniform; base/head paired change band in the PR comment (FR-20–FR-23).
- BDD-exact consequence-level importance — Fussell–Vesely, RAW, RRW,
  Birnbaum — per metric and end state, success branches included, summed
  exactly across event trees; Fussell–Vesely re-ranking in the PR comment
  (FR-24).
- Event-tree transfers followed exactly (one BDD per expansion, house
  overrides accumulated along the chain, cycles refused); transfer-only
  trees without an initiating event (FR-11).
- `rate-periodic-test` failure model; CCF group cap raised to 8.

**Model checking**
- Partition lint: every sequence table must cover the functional-event
  outcome space exactly once; the engine reports Σ P(sequence) and
  `quantify.py` fails on a deviation (FR-3, FR-13).
- File-index lint: no model file can be silently ignored; `includes` must
  name exactly the files loaded (FR-3).
- Dimensional rules, one table in the validator and the engine: a rate
  and its time on the same base, never converted (FR-25).

**Tooling**
- `python ci/canopy.py`: one entry point — `validate`, `quantify`,
  `report`, `compare`, `delta` (working tree vs a git ref, end to end),
  `viz`, `verify` (every check required before a commit) (FR-26).
- RiskSpectrum table-export importer, by-id cross-check, SQL extractor
  skeleton (FR-19).
- Consequence report: pooled minimal cut sets plus the exact importance
  table (FR-18, FR-24).

**Fixed**
- D-10: a transfer sequence whose end state was mapped to a metric was
  counted in it (engine and consequence report).
- D-11: the consequence report's order of tied rows depended on Python's
  per-process hashing.
- D-9: model files named `*.yml`, in sub-directories or hidden were
  silently ignored; the documented `includes` check did not exist.
- D-13: README claims about dimensional checks and the CI pipeline that
  did not match the implementation.
- D-4 to D-8: see the anomaly log (special-function inversions, schema
  coverage, compensated summation in the harness).

**Verification added**: validator regression suite (46 mutation cases,
partition lint against brute force), exhaustive unit-rule test (168
combinations, engine and validator), hand-computed transfer, importance
and CLI suites, property-harness uncertainty, importance and transfer
stages with negative controls, CI job requiring bit-identical results
from Rust 1.75 and the latest stable.

**Compatibility**: every v0.1.0 model remains valid (schema 0.1.0 with
additions); the demo model's CDF is unchanged at 2.208173e-8 /yr. Event
tree JSON gained fields (`importance`, `end_states`, `partition`,
`transfer_path`, `followed`); no field was removed.

## v0.1.0

The git-native loop on a PWR fragment: YAML model format, validator,
Rust ROBDD engine (exact probabilities, minimal cut sets, Birnbaum,
k-of-n, NOT/XOR, event trees with negated success branches, CCF
expansion), CI risk-delta comments, MEF export/import, HTML viewer, and
the V&V report (Aralia 41/43 exact against SCRAM).
