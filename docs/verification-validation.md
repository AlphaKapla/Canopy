# Software Verification and Validation Report

**Software:** Canopy — git-native PSA toolchain (quantification engine,
validators, exchange-format tools)
**Version under report:** git tag `v0.3.0`; engine crate 0.3.0; model
schema 0.1.0 (with backward-compatible additions since v0.1.0: optional
`initiating_event` for transfer-only trees); the model format is 0.2.0
since this report's last revision, published through the migration
machinery of FR-62. Evidence for previous
releases is kept where marked "at v0.1.0" (commit `9839e03`) or "for
v0.2.0". Requirements marked "Added after v0.2.0" are those of v0.3.0.
**Status:** living document — any pull request that changes verified
behavior or adds/removes evidence must update this report in the same
change set, subject to the same review.

---

## 1. Purpose and scope

This report collects and organizes the verification and validation
evidence for the software in this repository: the Rust BDD quantification
engine (`engine/`), the model validator (`ci/validate.py`), the Open-PSA
MEF exchange tools (`ci/export_mef.py`, `ci/import_mef.py`), the
RiskSpectrum migration tools (`ci/import_riskspectrum.py`,
`ci/crosscheck_rs.py`), and the comparison and reporting tooling
(`ci/compare.py`, `ci/consequence_report.py`, `ci/quantify.py`,
`ci/uncertainty.py`, `ci/importance.py`, `ci/canopy.py`, `ci/property_test.py`, `ci/crosscheck_scram.py`,
`ci/crosscheck_special_functions.py`, `ci/benchmark_mef.py`).

Vocabulary follows common V&V usage: **verification** asks whether the
software correctly implements its requirements ("did we build it right");
**validation** asks whether its results are correct against independent
references ("did we build the right thing"). The structure of this report
is informed by the expectations that regulators attach to PRA software
quality (in the US frame, the software-QA expectations behind
NRC RG 1.200's endorsement of the ASME/ANS PRA standard, with
NQA-1-style configuration control), without claiming conformance to any
of them — see §9.

### 1.1 Intended-use classification

The software is classified for **research, screening, teaching, and
process demonstration**. It is **not** qualified for licensing-basis or
safety-decision use. §9 states exactly what separates the current
evidence from a licensing-grade program. Every result in this report is
reproducible from the tagged commit using the commands in Appendix A.

---

## 2. Configuration management

Configuration control is inherited from the repository design rather than
bolted on:

* The model, schema, engine source, all V&V tooling, and this report are
  under git version control in one repository. A **git tag pins the exact
  software**: source, schema version, and (via `engine/Cargo.lock`) every
  third-party dependency at exact versions, so any result regenerates
  bit-for-bit from a checkout.
* Changes reach `main` either by pull request or, since v0.1.0, as
  direct pushes by the maintainer's development agent. CI runs the same
  pipeline on both (model validation and the validator's regression
  suite, engine unit tests on the latest stable Rust and on the minimum
  supported Rust 1.75, the tooling tests, and the 60-case randomized
  property harness, §5.2, at a fixed seed). On a pull request it blocks
  merge; on a direct push it can only report, so every direct push is
  preceded by a local `python ci/canopy.py verify` whose results the
  commit message records (CLAUDE.md, rule 7). This is weaker than
  review-before-merge and is stated as such (§9).
* Derived artifacts (quantification results, reports, the model viewer)
  are never committed; they are regenerated, which eliminates the class
  of error where stored results drift from the model that produced them.
* Naming: the software was renamed to **Canopy** after tag v0.1.0
  (commit "Rename software to Canopy"). The rename changes the crate,
  binary (`canopy`), and env var (`CANOPY_BIN`) names only — no
  verified behavior. Evidence commands in Appendix A use the new
  names; regenerating from the v0.1.0 tag requires the old binary
  name `psa-bdd`.
* The defect history (§7) is the git history itself; each entry cites
  its fixing commit's subject.

---

## 3. Requirements

Functional requirements (FR) and non-functional requirements (NFR)
verified by this report. Each is testable; §8 maps them to evidence.

| ID | Requirement |
|---|---|
| FR-1 | Parse the YAML model strictly: reject duplicate keys, fail on malformed input. |
| FR-2 | Validate every model file that has a schema definition against the JSON Schema; unknown fields are errors. Since format 0.2.0 that is every kind of model file — basic events, fault trees, event trees, parameters, house events and common-cause groups — so a field none of them ever allowed is an error rather than silently ignored (anomaly D-4). `model.yaml` has no definition: its keys are checked in `validate.py` (anomaly D-22, `docs/limitations.md`). Rules that span entities or files stay with the reference linter. |
| FR-3 | Enforce referential integrity: dangling references, gate cycles, duplicate IDs across files, and incomplete sequence tables are errors; so are sequence tables that do not partition the functional-event outcome space (overlapping paths, uncovered outcomes), model files that no loader reads (non-`.yaml` or hidden entity files, sub-directories, stray root YAML), missing required files, and a manifest `includes` index that disagrees with the files actually loaded. |
| FR-4 | Compute the exact top-event probability of a fault tree (no rare-event or MCUB approximation). |
| FR-5 | Compute the complete set of minimal cut sets of a coherent fault tree, with correct subsumption; a tautological function has exactly the empty cut set. When a listing is capped (`--mcs-limit N` below the number of cut sets — fault trees, event-tree sequences, truncated results, prime implicants), list the N most probable, ties aside. *(Listing clause added with V&V D-26.)* |
| FR-6 | Compute Birnbaum importance P(top\|x=1) − P(top\|x=0) per basic event, in time linear in the BDD size per variable. |
| FR-7 | Support k-of-n vote gates exactly, built in time polynomial in n (D-41); refuse a vote gate with k outside 1..n (D-39). |
| FR-8 | Compute exact probabilities for non-coherent logic (NOT/XOR); refuse to emit minimal cut sets for non-coherent logic rather than emit invalid ones (prime implicants instead, on request: FR-30). |
| FR-9 | Fold house events as compile-time constants; support per-run and per-sequence overrides. |
| FR-10 | Expand CCF groups per NUREG/CR-5485: alpha-factor (staggered and non-staggered) and beta-factor; reject MGL and oversize groups explicitly, any factor or total probability outside [0,1] (D-29), and a basic event that is a member of two groups or listed twice in one (D-39). |
| FR-11 | Quantify event-tree sequences exactly, with success branches contributing negated top gates; support bypassed events and per-sequence house overrides. Follow a transfer to an event tree of the model exactly — one row per target sequence, quantified as the conjunction of every hop's path on one BDD, house overrides accumulated along the chain (a later hop wins), nested transfers recursively, transfer cycles refused — and count its expansions, never the transfer row, in metrics and end-state groups; a transfer to a tree not in the model is reported and counted nowhere. A tree without an initiating event is transfer-only and is refused standalone. |
| FR-12 | Aggregate sequence frequencies into risk metrics per the manifest's end-state mapping, over every row except transfer rows (FR-11). |
| FR-13 | Sequence probabilities of a complete event tree partition the outcome space (sum to 1); the engine reports the sum per event tree and quantification fails when it deviates from 1 by more than 1e-9 on a tree without per-sequence house-event overrides. |
| FR-14 | Export models to Open-PSA MEF XML accepted by an independent implementation (schema-valid and semantically accepted by SCRAM). Extended by FR-53 and FR-54. |
| FR-15 | Import MEF fault trees, alpha/beta CCF groups and complementary-fork event trees with exact fidelity (export→import round trip reproduces quantification); refuse every other construct explicitly. Extended by FR-51. |
| FR-16 | Report base-vs-head risk deltas computed from two git revisions of a model. |
| FR-17 | Convert basic-event failure models (`probability`, `rate-mission`, `rate-repair`, `rate-periodic-test`) to point unavailability values using documented closed-form formulas, evaluated without cancellation at small rate × time (D-40): 1 − e^(−λt) as −expm1(−λt), the periodic-test average from its series below λT = 0.5. One Python copy (`ci/failure_models.py`) gives the exporter, the RiskSpectrum importer and the viewer the engine's numbers bit for bit. |
| FR-18 | Aggregate minimal cut sets (and, when present, prime implicants of non-coherent sequence logic, negated events never counted as failures) and the minimal-cut-set Fussell–Vesely measure for a named consequence (risk metric or end-state set), pooled across every qualifying sequence in every event tree, without altering any already-quantified frequency. (Exact importance for the same consequence is FR-24.) |
| FR-19 | Convert a RiskSpectrum table export into a model that quantifies identically to its hand-written equivalent (every sequence frequency, cut set, fault-tree probability and configuration result), deterministically (byte-identical re-runs), keeping the original record ids in `external_ids`; refuse every construct without a Canopy equivalent explicitly rather than approximate it, and log every numeric approximation. |
| FR-20 | Propagate state-of-knowledge uncertainty by Monte Carlo through the exact BDD: sample every quantity carrying a distribution — parameters, inline failure-model quantities, event-level distributions on `probability` events, CCF totals, initiator frequencies — once per iteration, with every event that references a quantity sharing its sample (state-of-knowledge correlation); lognormal with the point value as mean and EF = q95/q50, beta/gamma/uniform with mean equal to the point value; report mean, standard deviation, standard error of the mean and 5th/50th/95th percentiles per fault tree, sequence and metric; leave point results unchanged. *(Added after v0.1.0.)* |
| FR-21 | Monte Carlo random numbers are a pure function of (seed, quantity ID, iteration): results reproduce bit-for-bit from (tag, seed, N); separately quantified event trees combine iteration by iteration into model-wide metrics; quantities untouched by a model change keep their samples; sampled probabilities above 1 are clamped and counted, never hidden. *(Added after v0.1.0.)* |
| FR-22 | Refuse inconsistent or ambiguous uncertainty specifications, in the validator and in the engine when sampling: a point value that is not its distribution's mean (lognormal: must be positive; beta/gamma/uniform: within 1 %); invalid distribution parameters; an event-level distribution on a non-`probability` model; a quantity given two distributions; a distribution on a CCF group member. The RiskSpectrum importer places distributions accordingly and logs what it moves or drops. *(Added after v0.1.0.)* |
| FR-23 | When both sides are sampled, report each metric's distribution for base and head and, when N and seed match, the distribution of the paired change head − base. *(Added after v0.1.0.)* |
| FR-25 | Enforce dimensional consistency with one rule table, identical in the validator and the engine (which refuses to load an inconsistent model): probabilities and CCF totals `per_demand` or `dimensionless`; frequencies and initiating events `per_year`; each rate-based failure model's rate and time on the same base (`per_hour` with `hour`, `per_year` with `year`), never converted; a parameter's unit applies wherever it is referenced. *(Added after v0.1.0.)* |
| FR-26 | Provide one command-line entry point (`ci/canopy.py`) whose subcommands run the existing tools unchanged — identical output, exit codes propagated — plus `delta`, which quantifies the working-tree model and the same model at a git ref with one engine binary and compares them, always removing its worktree, and `verify`, which runs the checks required before a commit and stops at the first failure. Derived reports are reproducible: identical inputs give byte-identical output regardless of per-process hash seeds (NFR-1). *(Added after v0.1.0.)* |
| FR-28 | Offer Latin hypercube sampling as an alternative layout of the Monte Carlo deviates: per quantity, the N iterations visit N equal-probability strata once each, in an order keyed by (seed, quantity key) alone, jittered by a keyed uniform, keeping FR-21's properties (bit-for-bit reproducibility, additivity across processes, diff stability) given the same N; paired comparisons only between identical (N, seed, method). *(Added after v0.2.0.)* |
| FR-59 | Give model files one written form (`ci/canonical.py`, `canopy canon [--check \| --write]`): the canonical text of a file is a function of its data and its comments — header comment verbatim; block style, two spaces; the keys of a schema object in the property order of the smallest object of the schema or of the manifest holding them (at format 0.1.0 the house-event and CCF-group objects had no schema and their order was declared in `ci/canonical.py`, D-45; format 0.2.0 defines them and that declaration is gone, D-4), every other mapping in the order given; scalars-only mappings on one line when keyed by value / unit / param or by non-property names, scalar lists on one line, within 88 columns; one blank line before a block-valued key at the top two levels or among entity siblings; floats in the documented notation, read back exactly; strings plain when identifier-like, double-quoted otherwise and always for free text, non-printable characters escaped; long free text folded at 88 columns; comments kept with the key or list item they annotate. The data model is JSON's; anything else is refused. The canonical text must read back as the same data (types and ID order included) with the same comments, or the writer fails. The committed model is canonical (checked on every PR), and `canopy expand`, the MEF importer and the RiskSpectrum importer write through it. *(Added after v0.3.0.)* |
| FR-60 | Project a model into an SQLite database and back (`ci/sql_projection.py`, `canopy sql load \| dump \| path`). Git and the YAML files stay the only source of truth: the database is a derived, editable copy of one state of the model, under the git-ignored `.canopy/cache/<commit>/` (`<commit>-dirty` when the model has uncommitted changes), and CI fails if a database or `.canopy/` file is ever tracked (`sql_projection.py guard`). One row per entity, keyed by its ID, with its file and its position there (`_file`, `_ord`: both are data); entities held by another (gates, functional events, sequences) in their own table with their owner (`_parent`); nested fields as columns joined by `__`, the columns taken from `psa-model.schema.json` and, for fields the schema leaves open, from the data; a list, a formula or a mapping whose key order is data as one JSON column; an absent field is NULL; files that are not tables of entities (`model.yaml`) as one JSON document; the comments of each file by the key they annotate. **Exactness:** `load` ends by rendering every file from the database and fails, leaving no database, unless each is byte for byte the canonical form (FR-59) of the file on disk — so `dump(load(model))` is the canonical model. `dump` writes through the canonical writer, rewrites only the files whose text changed and makes every refusal before the first write: a file generated from a template (FR-41: the template is the source), a file edited on disk since the load (unless `--force`), a column added in SQL, text that is not JSON in a JSON column, a boolean that is not 0/1, a blob, a row whose owner or file does not exist, two rows with one ID in a file; at load, an explicit null (indistinguishable from an absent field) and an entity whose fields are not those of one known object. A comment whose key was deleted is reported, never moved. `dump` never deletes a file. The dumped model is validated like any other: the projection carries no constraints of its own. *(Added after v0.3.0.)* |
| FR-61 | Load quantification results beside the model in the SQL working copy (`ci/sql_results.py`, `canopy sql results FILE`): a results file of `quantify.py` becomes the tables `r_event_trees`, `r_basic_events`, `r_sequences`, `r_end_states`, `r_metrics`, `r_metric_totals`, `r_cut_sets` (one row per listed minimal cut set or prime implicant, ranked as listed), `r_cut_set_events` (one row per event, `negated` 0/1), `r_importance` (per tree, per metric or end state, per event), `r_importance_model` (per metric over all event trees), `r_uncertainty` (mean, 5th, 50th, 95th percentile and standard deviation of a sequence, a metric or an importance measure) and `r_meta` (file, SHA-256, method, cut-off, samples, seed), joinable to the model's tables by ID. Every number is the file's own double, neither rounded nor recomputed, except the two sums the reports print: a metric over the event trees (`ci/bounds.py`) and model-wide importance (`ci/importance.py`, FR-24). Bounds are never values (FR-42): for a truncated result `frequency_per_year` / `value_per_year` are NULL and `*_lower_bound` / `*_upper_bound` hold the bounds; for an exact one all three hold the value; one truncated tree makes a metric total a pair of bounds and leaves `r_importance_model` empty. The load is one transaction — on any refusal the tables are as they were — and replaces earlier results. Refused: a file naming an event tree or sequence that is not in the model's tables, or a sequence with another end state (a consistency check by ID, not proof that the file was computed from this model state); an entry that is not an event-tree result; a value that is not a number; a cut set naming an event twice; a database not made by `sql load`. Results are derived: `dump` never reads the `r_*` tables, `sql load` starts without them, and `dump` reports that they describe the model as loaded once the model in the database has been edited. Not loaded: Monte Carlo draws, per-configuration results, fault-tree results. *(Added after v0.3.0.)* |
| FR-62 | Give the format version teeth (`ci/schema_version.py`, `ci/migrate.py`, `canopy migrate [--write] [--to V] [--list]`). (a) The versions of the model format are a published, ordered list; a model states its own in `model.yaml` (`schema_version`), and the validator refuses any model whose version is not the current one — older (with the command to run), unknown, missing, or not a quoted string. (b) The format is pinned: a SHA-256 over the JSON Schema as data and the field lists the tools keep in code (manifest keys, fields of house events and CCF groups) is recorded per version in `ci/fixtures/schema-versions.json`, and CI fails when the declared format differs from the pin of the current version, when a version has no pin, or when two consecutive versions have no registered migration: a format change cannot be made without a new version and its migration. (c) `canopy migrate` brings a model of an older version to a target (default: current), one registered step per consecutive pair; it writes through the canonical writer (FR-59) with comments kept by key and a dropped comment reported; rewrites only files whose content changes; validates a model migrated to the current version in a scratch copy and refuses, with the validator's messages, a result that is not valid; and makes every refusal before the first write: unknown, missing or non-string version, a downgrade, an unknown target, a step missing from the chain, a step that raises, deletes a file or sets `schema_version` itself, a step that changes a file generated from a template (FR-41). Without `--write` it prints the diff and writes nothing. One version exists (0.1.0, pinned 15 November 2026 — the format grew by additions under that number before); the chain of steps is empty. Not covered: the engine does not read `schema_version`; rules enforced only in validator code are outside the pin; templates are not migrated. *(Added after v0.3.0.)* |
| FR-63 | Constraints in the SQL working copy, and the validator on the model in the database (`ci/sql_projection.py`). (a) `sql load` builds tables that carry, as SQLite constraints generated from `psa-model.schema.json`, what the schema states of a scalar column: an enumeration or constant, a number and its bounds, a text and its minimum length, an ID pattern (as `GLOB`, for the one pattern shape the schema uses), and the ID pattern of the table's `_id`; plus the structural ones: unique `_id` in top-level tables and gates, valid JSON in a JSON column, 0/1 in a boolean column. A column met in several `oneOf` branches is constrained only by what every branch agrees on. Each constraint is named `table.column: rule`, which SQLite prints on failure. (b) References held in a column — `_parent`, a `…__param` column, a column whose schema pattern is a gate or parameter ID — are foreign keys, deferred to COMMIT; SQLite enforces them only on a connection with `PRAGMA foreign_keys = ON`. (c) The constraints are a subset of the validator: a model the validator accepts must load. A model that breaks one (or a foreign key, checked at the end of `load`) is refused, naming file, row and rule, unless `--no-constraints`, which builds the tables without any (`meta.constraints` records which). (d) `sql check` reports the dangling column references (`PRAGMA foreign_key_check`), then runs `validate.py` on the model as `dump` would write it, in a scratch copy: exit 1 with the problems, 0 when valid; the model directory is never touched. Not constrained at the statement: references inside formulas and paths, cycles, CCF membership, unit rules, the partition (all reached by `sql check`); text fields of house events and CCF groups (no schema). Exactness (FR-60) is unchanged. *(Added after v0.3.0.)* |
| FR-64 | Keep the viewer usable on large fault trees (`viz/template.html`). A fault tree is laid out whole and kept in memory; the page holds only the nodes and edges that meet the viewport (plus a 120-pixel margin), redrawn as the view moves — every node whose box meets the viewport must be in the page, at any pan or zoom. Below a scale of 0.3 a node is a plain rectangle in its colour (changed entities in their diff colour). A minimap is shown whenever part of the diagram is out of view or the scale is below 0.3: all nodes, changed ones emphasised, a frame for the part in view; a click or drag in it centres the view on that place. Its axes are scaled independently. A tree that cannot be shown whole at a scale of at least 0.12 opens at its top gate at that scale. Past 20,000 node instances, a subtree whose gate is already drawn elsewhere starts folded, the page states how many, and a double-click unfolds it. Small trees are drawn whole as before. Selection and folding survive redrawing. Event trees are culled the same way since FR-69. *(Added after v0.3.0.)* |
| FR-65 | Relative cut-off for event trees (`ci/quantify.py --truncated-relative R [--relative-to METRIC]`, 0 < R < 1; `canopy quantify` passes it through): truncated results (FR-39, FR-42) in which every minimal cut set of a sequence's failure logic whose frequency f_t × P is at least R × M is retained, M being the chosen risk metric summed over the event trees. Tree t is truncated at the cut-off min(R × L / f_t, c) on probability, where f_t is its initiating frequency, L a lower bound on M and c the cut-off of the estimation pass that gave L: all trees at c = R, then R/100, R/10⁴, … until the metric's lower bound is positive. A tree whose cut-off equals c is not run again (D-23). A metric whose bounds are both zero has no reference: the first pass stands. The metric is the model's only one, or `--relative-to`; several metrics without it, or an unknown one, are refused. Each tree's results add `relative_cutoff`, `cutoff_metric`, `cutoff_reference_per_year`, `estimation_cutoff` to the truncated results, whose `cutoff` is the tree's own. Refused: with `--truncated`, `--samples`, `--prime-implicants`, `--one-process` (one cut-off per process), `--configurations`; a ratio outside (0, 1). The engine is unchanged: the bounds are those of FR-39 at each tree's cut-off. *(Added after v0.3.0.)* |
| FR-66 | Ship a reference model (`reference/`, templates in `reference-templates/`, described in `reference/README.md` and `docs/reference-model.md`): a complete generic PWR Level 1 internal-events PSA — 7 initiating events, 8 event trees (one transfer-only), 40 sequence rows and 65 after transfers, 24 fault trees, 73 gates including one two-of-three vote, 115 basic events of which 110 are generated from 76 component instances of 21 component types, 11 common-cause groups (9 alpha-factor pairs, one 3-member alpha-factor group, one beta-factor pair, every one of them carrying a Dirichlet distribution on its factors), 4 human failure events, one conditional split fraction written as a basic event, 33 parameters, 2 risk metrics one of which is a subset of the other, 5 named configurations, 2 house events. The data is illustrative generic data of the published order of magnitude and every provenance block says so; the model's quantified CDF is about 7.4e-6 /yr. It validates with no warning, quantifies exactly in under a second, and carries no committed derived artifact. Every tool must handle it: validator, canonical writer (`canon model reference --check`), template expander, engine, reports, viewer, SQL projection and results, MEF export and import, uncertainty, configurations, truncation. Its invariants are checked by `ci/test_reference_model.py` with no stored expected value, so that a data change never has to touch a test; numeric regressions are caught by the risk-delta comment. Sequence-dependent success criteria are written as a second set of gates (`reference/fault-trees/ft-loop.yaml`, 27 duplicated gates) because Canopy has no branch-scoped boundary conditions; the test asserts each variant is its original with the variants substituted, so the duplication cannot drift. The model is a fixture, not a validation case: it has no independent oracle. *(Added after v0.3.0.)* |
| FR-67 | Build the documentation site (`ci/build_site.py`, `canopy site OUT --revision REV`) and publish it per tag (`.github/workflows/pages.yml`, on `v*` and on request). Every document written for a reader — the README as the landing page, `docs/*.md`, `ROADMAP.md`, `CHANGELOG.md` and `reference/README.md` — is rendered to HTML with one navigation, the revision shown on every page, and the links between them rewritten to the site's own pages; a link to a repository file that is not part of the site becomes a link to that file on GitHub **at the revision being built**, so no link dangles and none points at another version. The interactive viewer (FR-40, FR-64) is built for each model from that revision's own quantification and linked from the navigation, so a tag's site carries the model as it quantified there. Output is deterministic: the same revision gives byte-identical files. The site is a derived artifact, never committed (`_site/` is ignored), and the only rendering dependency is `markdown`, pinned in the workflow. Refused: a model directory that does not exist, a `--model` argument without `=`, a document listed in the site but missing from the repository. Deployment needs GitHub Pages set to "GitHub Actions" once in the repository settings; until then the build runs and uploads the site and only the deploy job fails. *(Added after v0.3.0.)* |
| FR-68 | Ship editor support for authoring a model (`schema/editor/*.schema.json`, `.vscode/settings.json`, `.vscode/canopy.code-snippets`, `.vscode/extensions.json`, described in `docs/editor.md`). One JSON Schema entry point per file kind the format defines, each a `$ref` into `schema/psa-model.schema.json` and each deliberately without an `$id`, so the relative reference resolves against the file's own location in any YAML language server; `.vscode/settings.json` maps a glob to each, so the four schema-backed kinds are checked while an author types in any model directory, this repository's two included. Fourteen snippets write the entities an author writes most, `provenance` block included. Checked by `ci/test_editor_support.py`: the entry points cover exactly the definitions the schema has, accept every committed file of their kind in both models and reject a file of another kind, a basic event without provenance and an identifier that breaks its prefix rule; every glob names a schema that exists and matches exactly the files of its kind; and every snippet, expanded with its default placeholders, parses as YAML and validates against the schema of the file it belongs in, so a snippet cannot drift into writing what the format refuses. Every kind of model file the format defines has an entry point: four at first, and all six since format 0.2.0 gave house events and common-cause groups their definitions (D-4, F-12). `model.yaml` has none, its keys being checked in code (D-22), and is matched by no glob. The editor sees one file at a time, so references, units, cover and mean checks stay with `ci/validate.py`, which `docs/editor.md` states. *(Added after v0.3.0.)* |
| FR-69 | Keep the viewer usable on large event trees (`viz/template.html`), as FR-64 did for fault trees. An event tree is laid out whole from its flat sequence table and kept in memory as the scene: the initiating event, a column header per functional event, a branch point per split and a chip per sequence, each with its own box, and the branch segments. The page holds only the items and segments that meet the viewport (plus the same 120-pixel margin), redrawn as the view moves — every item whose box meets the viewport must be in the page, at any pan or zoom. Below a scale of 0.3 a sequence is a plain rectangle in its end state's colour (changed sequences in their diff colour) and the headers and branch points, unreadable there, are left out. The minimap paints a mark per sequence and per initiating event, changed ones emphasised; a tree that cannot be shown whole at a scale of at least 0.12 opens at its head at that scale. A tree of more than 50 sequences states how many it laid out. Small trees are drawn exactly as before, and selection, the diff rings and the click-through from a column header to its fault tree survive redrawing. *(Added after v0.3.0.)* |
| FR-70 | Tighten the upper bound on the retained union by taking the min-cut bound over blocks of cut sets instead of single ones (`engine/src/main.rs`, `Truncator::block_upper`). A cut set's indicator is an increasing function of independent basic events, so any family of them is associated (Esary, Proschan and Walkup 1967) and P(∪ⱼ Gⱼ) <= 1 − Πⱼ (1 − P(Gⱼ)) holds for **any** partition of the retained cut sets into blocks: singleton blocks give the min-cut bound of FR-56 exactly, one block gives P(R) itself. Blocks are grown as large as the budget allows — each unassigned cut set, most probable first, seeds a block that grows breadth first over the "shares an event" graph (walked through an index by event, never materialising its edges) up to `BLOCK_CUT_SETS` = 512 cut sets — and each block's own union is computed exactly on a BDD within the lower budget, but never within less than `BLOCK_MIN_BUDGET` = 4,096 nodes, a block being small by construction. A block whose union does not fit is halved and its halves combined by the same inequality, down to a single cut set (exact) or to `BLOCK_ATTEMPTS` = 8 attempts, after which that block falls back to the min-cut bound over its members: the bound degrades to FR-56's, never fails. The blocks are combined by `min_cut_upper` itself, so the arithmetic is the non-cancelling one of D-38 (D-48), and the result is rounded outward by 8 ulps so that it stays above the union even where the blocks reproduce it exactly. Cut sets beyond the listing cap are covered by Σ P over them. The bound is reported as `retained_upper_bound`, `retained_upper_method` and `retained_upper_blocks`; the exact path (FR-34) and every non-truncated result are untouched. *(Added after v0.3.0.)* |
| FR-71 | Import the fault trees and basic events of a SAPHIRE project from its MAR-D ASCII export, and write them back (`ci/import_saphire.py`, `ci/export_saphire.py`). Read: `.FTL` logic, `.BEI` event data, `.BED`/`.GTD`/`.FTD` descriptions, `.FAD` project. Every other MAR-D file refuses the import by name — event trees, sequences, end states, change sets, recovery rules, compound-event libraries, phases — because a project whose event trees were dropped is a different model. Calculation types 1, 3, 5 and 7 map to `probability`, `rate-mission`, `rate-repair` and `rate-periodic-test`, whose closed forms are the same, so the point value is the same number; T and F become house events; V, C, I, S, E, G, H and the version 6 codes are refused. Uncertainty codes L, B, G and U become `lognormal`, `beta`, `gamma` and `uniform`, the MAR-D value being the distribution's mean (alpha = mean x b / (1 - mean), scale = mean / a, lower = 2 x mean - upper); for calculation types 3, 5 and 7 the distribution goes on the failure rate, which `docs/saphire-import.md` states as an interpretation to confirm; every other code is refused. Gate types AND, OR, k/n, NAND, NOR, TRAN and CONT map to Canopy formulas, TBL is refused; a tree's top gate is the one no other gate of that tree uses, and a tree with none or with two is refused, as are a gate name in two trees, a transfer out of the export, a duplicate input and a k/n whose n is not its input count. Names become IDs by the grammar of FR-19 and FR-51, the original kept in `external_ids`, with a provenance block per entity and a `conversion-log.md` beside the model. The export refuses what MAR-D cannot state exactly (a parameter reference, a frequency model, `per_year`, a distribution without a code, a nested formula, a name over 24 characters, a model with event trees or CCF groups) and the round trip is a fixed point after one cycle. *(Added after v0.3.0.)* |
| FR-58 | Tighten the truncation error bound and the lower bound at full scope, rigorously. (a) Exact lost terms within a node budget (`--lost-budget N`, default 8,388,608 ZBDD nodes, at most 1,048,576 per product; 0 = covering terms only, FR-34 as before): a block of dropped pairs is recorded as the pairs themselves when they fit and sum to less than its covering side; a lost term of an AND operand, or of a partial product, is multiplied by every other operand of the gate whose minimal cut sets are all retained (nothing lost) and number at most 16 (their product at most 256), when the result fits and sums to no more. Every cut set below the cut-off still contains a lost term; the retained set and the lower bound do not depend on the budget. (b) The Bonferroni pair sum (FR-56) as ((Σ P)² − Σ P²)/2 plus a correction over the pairs of cut sets sharing an event, found through an index by event, over the most probable retained cut sets — up to 1,000,000, halved while those pairs exceed 2 × 10⁸, never below 20,000; the min-cut bound over up to 1,000,000. *(Added after v0.3.0.)* |
| FR-57 | Benchmark truncated quantification at full scope on synthetic models (`ci/generate_fault_tree.py`, `ci/benchmark_synthetic.py`): generate coherent fault trees as MEF, deterministically from a seed — `random` (a random DAG with the parameter set of published engine benchmarks) or `psa` (components of one or two failure modes, trains, front-line systems over AND or 2-of-3 trains with a common-cause event, support systems shared by trains, sequences of an initiator and failed systems, an OR top) — import them through the MEF importer, quantify each exactly and truncated under a timeout and a memory cap, and gate on every truncated run completing and, wherever the exact BDD also completes, the exact P(top) lying within the bounds (relative slack 1e-12); report the rest (exact outcome, bounds, width, how each bound was obtained, time, memory). *(Added after v0.2.0.)* |
| FR-56 | Keep truncated bounds within memory (`--lower-budget N`, default 4,194,304; 0 = unlimited): build the BDD of the retained union within N nodes (its apply cache within 4N entries); when it fits, report FR-34's lower bound unchanged; otherwise report the best of three lower bounds — the exact union of the retained cut sets of probability ≥ a split walking down by decades (`partial`), the degree-2 Bonferroni sum Σ P(Cᵢ) − Σᵢ<ⱼ P(Cᵢ ∧ Cⱼ) over the most probable retained cut sets (`bonferroni`; 20,000 at v0.3.0, more since FR-58), the most probable retained cut set (`single`) — and bound P(R) above by the better of P(inside) + Σ P(outside) and the min-cut upper bound 1 − Π(1 − P(Cᵢ)) over every retained cut set, computed without cancellation (D-38) and never above Σ P(Cᵢ) (Σ P(Cᵢ) beyond the listed cut sets: 20,000 at v0.3.0, 1,000,000 since FR-58), P(top) by that plus the error bound (FR-46 tightening over the cut sets inside); minimize the lost terms and drop those containing a retained cut set within 16N steps (the operation cache dropped at 2²⁴ entries), else sum them as recorded; report `lower_bound_method`, `lower_bound_split`, `cut_sets_outside_lower_bound`, `truncation_error_filtered` (per side for event trees); results identical to FR-34/FR-46 wherever the union and the filtering fit. *(Added after v0.2.0.)* |
| FR-55 | Cross-verify against SCRAM, on demand, the transfer expansions (each generated case's transfer variant exported with the transfer as a MEF link: SCRAM's sequence probabilities under each initiating event equal Canopy's, the followed rows under the target's names) and the Monte Carlo (each generated case's uncertainty variant exported with its distributions: SCRAM's mean of every sequence probability within 5 standard errors, plus its 6-digit report, of the exact expectation); count, not fail, a distribution SCRAM's own sample-domain check refuses. *(Added after v0.2.0.)* |
| FR-54 | Export a transfer to an event tree of the model as a MEF event-tree link (a sequence defined by `<event-tree name=.../>`), which a MEF engine follows as Canopy does and Canopy's importer reads back as the same transfer; a transfer to a tree outside the model as an ordinary sequence, with a note. *(Added after v0.2.0.)* |
| FR-53 | On request (`export_mef.py --uncertainty`), export distributions as MEF random deviates whose mean is the point value: a parameter with a distribution as a `<define-parameter>` shared by its uses, an inline or event-level distribution of a probability as a deviate in place, a rate-mission event with an uncertain input as `<exponential>`, a CCF total as its group's `<distribution>` or, pre-expanded, each expanded event as coefficient × a parameter holding the total; refuse, rather than drop, CCF factor uncertainty, distributions on rate-repair and periodic-test inputs, and a beta, gamma or uniform whose point value is not its mean. A raw export of a model with non-staggered CCF groups imports back with every distribution identical. *(Added after v0.2.0.)* |
| FR-52 | Import MEF distributions and exponential failure models: lognormal (mean, error factor, level — converted to the error factor at 0.95 when the level differs — or mu, sigma), gamma, beta and uniform deviates as Canopy uncertainty blocks with the mean as point value, where Canopy holds a distribution (basic-event probability, exponential rate, CCF total, initiating-event frequency); a distribution held by a parameter as a Canopy parameter, so that its uses share one sample per trial as in SCRAM; `<exponential>` (rate, time) as rate-mission, the rate per hour, the time a constant expression of the mission time given with `--mission-time` (never assumed). Refuse normal and histogram distributions, a distribution used as a constant, rates in other units and other time-dependent models. Agree with the Monte Carlo results SCRAM's test suite publishes. *(Added after v0.2.0.)* |
| FR-51 | Import MEF models as SCRAM reads them: several files as one model; names resolved as SCRAM does (an element of a private fault tree, or declared private, is known outside its tree only by its full path `Tree.name`; a reference looks in its own tree's scope first, then among public names, or full paths when dotted; event ids unique across gates, basic and house events); constant expressions (float, int, parameters, add, sub, mul, div, neg) evaluated to numbers wherever MEF allows an expression, the provenance saying so; event trees with split fractions (a fork whose two paths collect expressions summing to 1 within 1e-9: the failure path's fraction becomes a basic event, the failure path chosen by its state name, else the second path, with a conversion note), named branches expanded in place, a functional event that collects different formulas or fractions in different branches imported as one functional event per distinct one, sequences linked to another event tree imported as transfers, functional events forked in declaration order. Refuse with a specific message, never a traceback, every other construct (forks of one or three paths or collecting nothing, mixed collect kinds in one tree, instructions, rules, cyclic branches or links, non-constant expressions, components, out-of-range CCF data) and every input SCRAM's own tests reject, except documented deviations. Agree with every value SCRAM's test suite publishes for the bundled inputs Canopy imports. *(Added after v0.2.0.)* |
| FR-50 | Compute every importance cofactor P(f \| x = 1), P(f \| x = 0) of a flat plan in one sweep — bottom-up probabilities, top-down reach probabilities, and range sums over the levels each edge skips, without subtraction — for fault-tree Birnbaum importance and consequence-level importance, agreeing with two passes per variable (`--cofactors per-variable`, kept as the reference) to rounding; a plan whose variables are out of the BDD order falls back to the passes. *(Added after v0.2.0.)* |
| FR-49 | In truncated quantification, memoize each gate's retained set and lost terms by the values of the house events it reaches (not by the whole house configuration), so that rows whose per-sequence overrides agree on them reuse it; results identical to building every gate afresh under each configuration. *(Added after v0.2.0.)* |
| FR-48 | In the viewer's diff (FR-40), report the named configurations of `model.yaml` as entities — added, removed, or changed with the fields that changed (label, house-event overrides, parameter overrides), compared exactly, with their base values — and show each configuration's overrides, linked to their house events and parameters. *(Added after v0.2.0.)* |
| FR-47 | On request (`--truncated-relative R`, 0 < R < 1, fault trees), truncate at a cut-off relative to P(top): estimate a lower bound L on P(top) by truncating at R, R/100, R/10⁴, … until a pass retains something, then truncate at min(R × L, that pass's cut-off) (≤ R × P(top); the pass itself is kept when it is already that fine), so that every minimal cut set with P ≥ R × P(top) is retained; report R, L, the estimation cut-off and the cut-off used; a top with nothing retained and nothing lost is P(top) = 0 (cut-off 0); refuse event trees, R outside (0, 1), and the combination with an absolute cut-off, `--samples` or `--prime-implicants`. *(Added after v0.2.0.)* |
| FR-46 | Tighten truncation upper bounds within a node budget (`--upper-budget N`, default 1,048,576; 0 = FR-34's sum bound): for a split c, P(top) ≤ P(R ∪ L≥c) + Σ P(L<c) — the retained cut sets' union with the lost terms of probability ≥ c computed exactly on a BDD, the others summed — c walking down by decades from the most probable lost term while the BDD fits the budget, the tightest value kept; never above min(1, lower + error bound); the method (`exact`, `sum`, `hybrid` with its split, `union`) reported per bound; for event trees on both sides of every sequence. *(Added after v0.2.0.)* |
| FR-45 | In the viewer's diff (FR-40), report parameters and CCF groups as entities of their own — added, removed, or changed with the fields that changed (a parameter's value, unit, uncertainty, label, provenance; a group's model, members, total, factors, testing, factor uncertainty, label, provenance), compared exactly — with their base values; give each parameter the basic events, CCF groups and initiating events that reference it, and each basic event its parameters and CCF groups. *(Added after v0.2.0.)* |
| FR-44 | Quantify several event trees in one process on request (target `ET-A,ET-B,…` with `--json`; `quantify.py --one-process`): one model load, one compiler shared by every listed tree (use counts over all their rows; house changes between trees as between rows, FR-43), one JSON object keyed by tree ID whose values agree with each tree quantified in its own process (probabilities, frequencies, importance and Monte Carlo draws within 1e-12, identical cut-set and prime-implicant sets); refuse text output, non-event-tree targets, duplicates, unknown and transfer-only trees; single-tree output unchanged. *(Added after v0.2.0.)* |
| FR-43 | With one compiler per event tree (FR-38), when a row's house-event values differ from the previous row's, drop exactly the cached gates that reach — through their formula or any gate it references — a house event whose effective value changed (an override added, removed or changed; an override restating the current value changes nothing) and keep every other cached gate; results as with a fresh compiler per row (probabilities and frequencies within 1e-12, identical cut-set and prime-implicant sets). *(Added after v0.2.0.)* |
| FR-42 | Carry truncated event-tree results (FR-39) through the pipeline: `quantify.py --truncated CUTOFF [--order-limit K]` (and `canopy quantify` / `canopy delta`) quantifies every event tree and named configuration that way, checking on every run — as FR-13 does for sums — that each tree's own rows' probability bounds sum to an interval containing 1 and that a followed transfer's expansions' summed bounds overlap the row's own (per-sequence house overrides exempt); the delta report, the consequence report, the appendix and the viewer show bounds [lower, upper] wherever they showed values, printed outward (a value within 1e-12 relative of the printed decimal excepted), a change as the interval [L_head − U_base, U_head − L_base] (and the ratio [L_head / U_base, U_head / L_base] when L_base > 0), and a share of a bounded total as f / U .. f / L; a bounded value counts as changed when either bound moves by 1e-9 relative or more (the threshold of point values); a bound is never read or shown as a value, and exact results are reported exactly as before. *(Added after v0.2.0.)* |
| FR-41 | Offer templates as an authoring aid that never replaces the flat model: `canopy expand` writes each basic-event file generated from component types and instance files (fields, order and number notation of a hand-written file; each number reading back exactly; a GENERATED header naming the template), refusing to overwrite a hand-written file or to generate an event also defined by hand; `canopy expand --check` (CI) fails unless every generated file is exactly what its template produces today, exists, and still has a template. The engine never reads templates. *(Added after v0.2.0.)* |
| FR-40 | Show what a model change does (`viz/build_viz.py --base BASE [--base-results]`, `canopy delta --viewer`, CI artifact on pull requests): every basic event, gate, fault tree, house event, event tree and sequence added, removed or changed between two models, with the fields that changed and their base values, and sequence frequencies and metrics base → head — a relative change of 1e-9 or more counting as changed (the threshold of `ci/compare.py`), probabilities and frequencies compared only when both sides have results; exact (nothing missing, nothing spurious), deterministic, and without `--base` the model data unchanged. *(Added after v0.2.0.)* |
| FR-39 | On request (`--truncated CUTOFF` on an event tree, optionally with `--order-limit K`), give certified bounds on every sequence frequency and every metric, for coherent functional-event logic: P(sequence) = P(F) − P(F ∧ S) (F the conjunction of the failed tops, S the disjunction of the successful ones, both coherent), each side bounded as in FR-34; rows through transfers pool every hop's outcomes under the house overrides in effect at each hop; metric bounds sum their rows' bounds (transfer rows excluded); exact at cut-off 0; bounds only, never reported as a frequency; non-coherent functional events refused. *(Added after v0.2.0.)* |
| FR-38 | Compile each event tree's rows with one shared compiler by default (each functional-event top once per house-event configuration, BDD nodes shared, a collection safe point per row), deciding each row's coherence from its own tops, with results agreeing to rounding with a fresh compiler per row (`--compile per-row`, kept as the reference): probabilities, frequencies, importance within 1e-12, identical cut-set and prime-implicant sets. *(Added after v0.2.0.)* |
| FR-37 | Give model-wide importance under uncertainty: for each risk metric, the distributions (as FR-29) of the importance measures of the K events with the highest model-wide point Fussell–Vesely, from event trees sampled separately with the same N, seed and method, combined iteration by iteration (F = Σ F_t, F(x=v) = Σ F_t(x=v), a tree not depending on x contributing F_t); exactly the engine's own statistics for a single tree; refuse to combine when a tree depending on an event lacks its draws; in the PR comment, the events whose Fussell–Vesely distribution moved, base → head. *(Added after v0.2.0.)* |
| FR-36 | Propagate state-of-knowledge uncertainty on CCF factors: a group's `factor_uncertainty` (Dirichlet with parameters concentration × alpha_k — a Beta on β for a beta-factor group — whose means are the point factors) is sampled once per iteration through keyed gamma deviates `CCF-X/alpha_k` (FR-21's reproducibility and additivity kept), and every coefficient of the group is recomputed from the sampled factors with the point expansion's own formula (staggered or non-staggered), independently of the group total; point results unchanged by the block; malformed blocks refused by the validator and the engine. *(Added after v0.2.0.)* |
| FR-35 | On request (`--reorder`, `--reorder-threshold N`), reorder the variables dynamically by sifting at garbage-collection safe points without changing any result beyond rounding: probabilities, frequencies, importance and conditional frequencies within 1e-12 relative, identical cut-set and prime-implicant sets, from either static order; sifting never ends with a larger BDD than it started from; the run is reproducible bit for bit (no dependence on hash seeds); the default order and its outputs unchanged. *(Added after v0.2.0.)* |
| FR-34 | On request (`--truncated CUTOFF`, optionally with `--order-limit K`), quantify a coherent fault tree from its significant minimal cut sets instead of the exact BDD: retain exactly the minimal cut sets with probability ≥ the cut-off (and at most K events), built bottom-up without forming untruncated products; report the exact probability of their union as a lower bound on P(top) and, as an upper bound, the lower bound plus Σ P over covering terms of every dropped product not covered by a retained cut set (capped at 1); label the result as bounds, never as the probability; refuse non-coherent logic, event trees, and the combination with sampling or prime implicants. The exact method stays the default and is never replaced automatically. *(Added after v0.2.0.)* |
| FR-33 | Offer an alternative static variable order (`--order rdfs`, reverse-operand depth first) without changing any result beyond rounding: probabilities, frequencies, importance and conditional frequencies within 1e-12 relative, identical cut-set and prime-implicant sets; the default order and its outputs unchanged. *(Added after v0.2.0.)* |
| FR-32 | Generate the model's report appendices (risk metrics, initiating events, parameters, basic events, CCF groups, house events, event trees, fault-tree gates) from the model and the engine's results: every entity exactly once, every number copied from the model or the results (never recomputed), every provenance block verbatim, reproducible output. A derived artifact, never committed. *(Added after v0.2.0.)* |
| FR-31 | Quantify each named configuration of the manifest (house-event and parameter point-value overrides) next to the base case, with results identical to quantifying the model edited to say the same thing; report each configuration base → head and against the base case; validate that every referenced house event and parameter exists with a boolean or non-negative numeric value. *(Added after v0.2.0.)* |
| FR-30 | On request, list the prime implicants of a fault tree, and of the failure logic of each non-coherent event-tree sequence (delete-term convention) — minimal products of events and negated events implying the top event, each with its probability — exactly (equal to the minimal cut sets on coherent logic), optionally limited to at most K literals by a construction that is itself truncated; the same order limit applies to minimal cut sets. *(Added after v0.2.0.)* |
| FR-29 | On request, give the distributions of the consequence-level importance measures (F(x=1), F(x=0), Birnbaum, FV, RAW, RRW) of each metric's K highest point-FV events over the Monte Carlo iterations, computed per iteration by the exact cofactor method of FR-24 under the sampled inputs; ratios with a zero denominator counted, never summarized as numbers. Per event tree. *(Added after v0.2.0.)* |
| FR-27 | Collect garbage in the BDD arena (mark and compact at gate-compilation safe points, gate BDDs released after their last reference) without changing any output: every function, probability, cut set and importance identical with collection forced at every safe point and with collection disabled; survivors keep their relative order so children precede parents. *(Added after v0.2.0.)* |
| FR-24 | For every risk metric and end state of an event tree, compute the exact conditional frequencies F(x=1) and F(x=0) of every basic event x the group's sequences depend on — success branches included, no cut-set or rare-event approximation — and from them Birnbaum F(x=1) − F(x=0), Fussell–Vesely (F − F(x=0))/F, RAW F(x=1)/F and RRW F/F(x=0), reporting a ratio with a zero denominator as undefined, never as a number; the group total equals the reported metric value bit for bit. Combine these exactly across event trees into model-wide importance for a metric or end-state set (consequence report), and report Fussell–Vesely re-ranking between base and head. *(Added after v0.1.0.)* |
| NFR-1 | Any historical result is reproducible bit-for-bit from a git tag. |
| NFR-2 | Unsupported constructs fail loudly with a specific error; the software never silently approximates or omits. |

---

## 4. Verification

### 4.1 Static verification (every PR, blocking)

`ci/validate.py` verifies FR-1/2/3 on the committed model: strict YAML
parse with duplicate-key rejection, JSON Schema validation with
`additionalProperties: false` throughout, reference linting (dangling
IDs, gate cycles with the cycle printed, cross-file ID duplication,
sequence-table completeness, the partition lint, CCF factor
normalization), the file-index lint, and the uncertainty rules of FR-22.

The **partition lint** treats each sequence path as a cube over the
functional-event outcomes (bypassed = either) and requires the cubes to
be pairwise disjoint and to cover {success, failure}ⁿ: an exact cover
makes Σ P(sequence) = 1 for any fault-tree logic, so a gap or overlap —
frequency silently missing from, or double-counted in, every metric — is
caught before quantification. Overlaps are found pairwise; uncovered
outcomes by a depth-first split over the functional events, pruned where
one cube leaves all remaining events free, which also counts them. The
**file-index lint** closes a gap found while writing it (anomaly D-9):
the loaders read fixed files and the top-level `*.yaml` files of
`basic-events/`, `fault-trees/`, `event-trees/`, so any other file there
was silently ignored; such files, sub-directories, hidden model files and
stray root YAML are now errors, and `includes` in `model.yaml` must name
exactly the files loaded.

**Generated files match their templates (FR-41, every PR, blocking).**
The validate job runs `canopy expand --check`: every model file generated
from `templates/` must be byte-identical to what the templates produce
today, must exist, and must still have a template (an orphaned generated
file fails); `ci/test_expand.py` runs beside it.

**Model files are in canonical form (FR-59, every PR, blocking).** The
validate job runs `canopy canon --check`: every file of the committed
model must be, byte for byte, what `ci/canonical.py` writes for its data
and comments; `ci/test_canonical.py` runs beside it.

**No database is committed; the SQL projection is exact (FR-60, every PR,
blocking).** The validate job runs `python ci/sql_projection.py guard`
(no tracked file under `.canopy/` or ending in `.sqlite`, `.sqlite3`,
`.db` or a journal of one) and `ci/test_sql_projection.py`: the demo
model loaded and dumped is the canonical model byte for byte, into its
own directory (nothing rewritten) and into an empty one (12 files); ten
edits made in SQL — a value, a text, a boolean, a formula, a new entity,
a removed one, a reordering, a move to another file, a new gate, a field
set to NULL — each change exactly the lines an author would have changed,
and the edited model passes the validator; every refusal of the
requirement, each with nothing written.

**Results in SQL are the results file (FR-61, every PR, blocking).**
`ci/test_sql_results.py` (quantify job) checks a hand-made file of two
event trees row by row — the metric total, and the model-wide
Fussell–Vesely values 0.125 and 0.1, worked out by hand; a prime
implicant with a negated event; a followed transfer; a truncated file's
NULL values — and then the demo model quantified by the engine: every
number bit for bit; sequence frequencies summed in SQL by end state equal
to the engine's end-state frequencies; and the pooled cut-set table (11
cut sets) and the exact importance table (12 events) of
`consequence_report.py`, an independent reader of the same file,
reproduced by one query each. The most frequent two-event cut set found
by joining results to the model, 3.52332e-9 /yr, is 0.0005 × 0.006 ×
0.9787 × 0.0012 by hand.

**Editor support matches the format (FR-68, every PR, blocking).**
`ci/test_editor_support.py` (validate job, and `canopy verify`) runs 15
checks: the four entry points cover exactly the file kinds the schema
defines and carry no `$id`; all 36 committed files of those kinds in the
two models validate through them; a file of another kind, a basic event
without provenance and an identifier that breaks its prefix rule are
rejected; every glob of `.vscode/settings.json` names a schema that
exists and matches exactly the files of its kind, and `model.yaml`, the
one file kind with no definition, is matched by none; all 14 snippets
expand to YAML that their schema accepts, and the check itself is shown to catch a snippet
from which `provenance` has been removed.

**The documentation site builds and its links hold (FR-67, every PR,
blocking).** `ci/test_site.py` (validate job, and `canopy verify`) builds
the site twice and requires byte-identical output, then checks every link
of every page: each one inside the site resolves to a file that exists,
no link to a Markdown file survives, anchors are kept, and any link out
of the site carries the revision. It checks that each page carries the
revision, marks itself current and links to every other page and viewer;
that tables, fenced code and the reference model's own README really
render; that a viewer is built and linked when a model is given; and the
four refusals. The link rewriting is also checked directly on the four
cases that matter: a relative link with an anchor, a link out of the
site, an absolute link and a bare anchor.

**The tools handle a plant-shaped model (FR-66, every PR, blocking).**
`ci/test_reference_model.py` (quantify job, and `canopy verify`) runs 24
checks on `reference/`, a complete generic PWR: it validates with no
warning, is canonical, matches its templates; its 7 trees quantify
exactly with every partition sum 1 and every metric total equal to its
end states' frequencies re-summed independently of the reporting code;
its 65 sequence probabilities survive an Open-PSA MEF round trip
(`--expand-ccf`) to 1.4e-16; its SQL working copy dumps back byte for
byte; its 5 configurations all quantify and none falls below the base
case; a 2,000-sample Monte Carlo run brackets every metric's point value;
the viewer builds; and the 27 duplicated loss-of-offsite-power gates are
each their original with the variants substituted. Seven mutants of the
model were injected and six were caught by the check that should catch
them (a drifted variant gate, a basic event dropped from a gate, a
non-variant tree pointing at a variant top, a placeholder provenance, the
grid term dropped from a bus gate, a common-cause member that does not
exist); the seventh, a changed parameter value, passes by design — this
file holds no expected numbers, and the risk delta is what reports a
numeric change.

**The migration machinery has run for real (FR-62).** Format 0.2.0 is
the first version published through it: the pin refused the schema change
until the version, its digest and its step were registered, and
`canopy migrate --write` then moved both committed models from 0.1.0 to
0.2.0, changing one line in each and reporting what the new version
reads more strictly. The step rewrites no model content, which is the
no-op case the requirement provides for.

**The format version is pinned and enforced (FR-62, every PR, blocking).**
`ci/test_migrate.py` (validate job) fails if the declared format is not
the one pinned for the current version, and checks the validator's four
refusals on the demo model. Since the real chain has no step, the
migration machinery is tested on a chain of the test's own ending at the
real current version: the demo model is rewritten into two invented
older layouts and migrated back over two steps, and the result must be
the demo model's canonical text byte for byte — with the real validator
run on it before anything is written.

**SQL constraints refuse nothing valid (FR-63, every PR, blocking).** The
property harness loads every generated model with the constraints on and
runs `sql check` on it: a refusal or a reported problem in a model the
validator accepts is a failure. `ci/test_sql_projection.py` makes
fourteen wrong edits that SQLite must refuse at the statement, and then
makes each of them in a database without constraints to show that `dump`
or the validator refuses it too — the constraints never go beyond the
validator.

**The viewer's page runs in a browser (FR-64, FR-69, every PR,
blocking).** The validate job installs Playwright's Chromium and runs
`ci/test_viz_page.py --require`: the demo model's trees drawn whole,
click, double-click, diff rings on a changed basic event and on a
changed sequence; then a synthetic tree of 1,902 basic
events and 1,031 gates (10,013 node instances), where the page must hold
a small fraction of the nodes, and where at five places — the view set in
the middle, a node at two opposite corners, after a drag and after a
click on the minimap — every node
whose box meets the viewport is in the page and none lies farther than
the margin outside it, computed in the test from the layout, not from
the culling code.

The same for an event tree (FR-69): the reference model with one
generated event tree of 4,096 sequences over 12 of its own top gates,
every functional event resolved in every sequence — the worst shape a
viewer can be given, of which a real event tree is a subset. The
generated tree is written through the canonical writer and passes
`ci/validate.py` before the viewer is built from it, so what is measured
is a model and not a fixture. The page must hold under a tenth of the
8,204 items; it must open at the head of the tree at scale 0.12 with
every drawn item a plain rectangle and no card; the minimap must be
shown and painted, and painted below the part in view — the sequences,
which the view frame alone would not account for; at five places — a
third of the way down, a sequence at each of two opposite corners, one
cut by the left edge with 150 pixels of it outside (more than the
culling margin), and after a drag — every item whose box
meets the viewport must be in the page and none farther than the margin
outside it; at scale 1 every drawn item must be a full chip carrying its
sequence ID; and a chip the culler drew must answer a click with its
details and its selection ring. Nine mutants of the event-tree page
logic were written and nine are caught — two of them only after the
checks this paragraph describes were strengthened (F-13).

What it buys, measured on that page built from the previous viewer and
from this one, opened side by side in the same browser at 1400×900:
40,999 elements in the page and 504 ms to show it, against 552 elements
and 48 ms; a selection, which redraws the diagram, 442 ms against 25 ms.
This is a page measurement on one machine, not a benchmark with a
tolerance: what CI gates is the element count and the soundness of the
culling, not the milliseconds.

**Negative testing (every PR, blocking):** `ci/test_validate.py` applies
58 targeted mutations to a copy of the demo model — one per error and
warning class: a missing model directory (D-30), duplicate key and
parse failure, unknown field, each kind
of dangling reference, gate cycle, cross-file duplicate event and gate,
undefined top gates, malformed and duplicate sequence paths, overlap,
uncovered outcome, uncovered sub-tree, CCF factor count/sum/range (alpha
factors each in [0,1] even when they sum to 1, D-29), a CCF total
probability above 1, CCF
factor uncertainty (not a Dirichlet, non-positive concentration, unknown
field, and a valid block that must pass clean),
undefined and single members, each FR-22 rule, each file-index rule,
missing required file and directory, the FR-25 unit rules (including a
shared parameter re-expressed in years, which must flag all four events
that use it and nothing else), unknown `model.yaml` keys (configurations
misplaced under `model:`, an unknown top-level and risk-metric key: D-22),
orphan and unmapped-end-state warnings — and requires the exit code, the specific message and, for
errors, the exact error count (so a mutation cannot pass by tripping an
unrelated check). The FR-22 case is the four-condition copy of the demo
model described here before (unknown parameter field, lognormal error
factor 0.9, event-level distribution on a `rate-mission` event, beta
mean 10× the point value): exactly those four errors. The engine refuses
the same model when `--samples` is given and quantifies it normally
without. The suite also checks the partition lint against brute-force
enumeration of all 2ⁿ outcomes on 300 random sequence tables (1–7
functional events; exact partitions built by random splitting with
bypass, then each with one sequence removed and with one random cube
added): every exact partition accepted, and on every table with a gap or
an overlap the lint's uncovered-outcome count equals the brute-force
count and an overlap is reported exactly when some outcome is covered
twice. **Negative control:** with the partition and file-index lints
disabled, the 12 cases that target them fail.

### 4.2 Unit tests (every PR, blocking)

46 distinct tests in the engine crate (the binary target runs all 46; the
library target re-runs the 37 in `bdd`, `reorder`, `uncertainty` and
`zbdd`). Expected
values are hand-computed, closed-form, or — for the special functions —
computed with SciPy 1.17.1, an implementation independent of the engine's
(corrected count history: an earlier revision double-counted the six
`bdd::tests` entries under a phantom "loader/serde tests (6)" row):

| Test | Verifies |
|---|---|
| `probability_exact` | FR-4 on a 2-train system against closed form |
| `mcs_two_train` | FR-5: exactly the four double cut sets |
| `mcs_subsumption` | FR-5: A OR (A AND B) yields only {A} |
| `vote_gate` | FR-7: 2-of-3 probability 0.028 and its 3 cut sets |
| `negation_probability` | FR-8: P(A AND NOT B) exact |
| `hash_consing_shares_structure` | BDD canonicity (identical index for identical function) |
| `ccf_tests::alpha_factor_two_pump_and` | FR-10: 2-pump staggered alpha case vs hand-derived closed form Q₂ + Q₁² − Q₂Q₁² |
| `ccf_tests::group_size_eight_beta_factor` | FR-10: group-size cap upper bound (n=8) — Q₁/Q₈ closed form, 247 combination events, intermediates exactly zero |
| `ccf_tests::beta_factor_ignores_testing_scheme` | FR-10, D-15 regression: a beta-factor group gives Q₁ = (1−β)Q_t and Q₂ = βQ_t under both testing schemes |
| `ccf_tests::group_size_nine_rejected` | FR-10: n=9 rejected explicitly (cap is 2..=8) |
| `failure_model_tests::periodic_test_unavailability` | FR-17: rate-periodic-test closed form 1 − (1 − e^−rT)/(rT) vs hand-computed value at rT=0.1 |
| `failure_model_tests::periodic_test_zero_rate_is_exact_zero` | FR-17: r=0 (or T=0) is the exact limit Q_avg=0, not the undivided 0/0 |
| `plan_cofactors_match_restrict` | FR-24: the plan cofactor P(f\|x=v) equals the probability of the restricted BDD on 200 random BDDs (AND/OR/XOR/NOT), satisfies P = p·P1 + (1−p)·P0, and is the plan value itself, bit for bit, for variables outside the support |
| `importance_tests::consequence_importance_hand_computed` | FR-24: two CD sequences over a shared event with a success branch (¬A∧B, A); F = 2.8e-4, F(A=1/0) = 1e-3/2e-4, F(B=1/0) = 1e-3/1e-4, FV/RAW/RRW/Birnbaum and ranking against closed form; the sequence independent of B enters F(B=·) unchanged; exact FV of A 0.2857 vs the minimal-cut-set 0.357 |
| `importance_tests::importance_undefined_ratios` | FR-24: F = 0 gives undefined FV/RAW/RRW; F(x=0) = 0 gives infinite (undefined) RRW, never a number |
| `unit_tests::rule_table_exhaustive` | FR-25: every unit and unit pair of every quantity group against a hand-written list of the valid ones (15 of 132); mixed-base message names both fields; missing units and unknown groups are problems |
| `zbdd::set_algebra_matches_reference` | FR-30: ZBDD union and exact difference equal Rust set operations on 300 random product families; canonical form (equal sets, equal nodes) |
| `zbdd::enumeration_limits` | FR-30: count and order limits of product enumeration; the empty product and the empty set |
| `zbdd::product_minimize_truncate_match_reference` | FR-34: ZBDD product, minimization, non-superset filter and truncation equal reference set computations on 300 random product families; truncation keeps exactly the products with fold probability ≥ cut-off and order ≤ K, and returns exactly the others as its dropped set |
| `zbdd::truncated_product_keeps_the_same_set_and_bounds_the_loss` | FR-34: on 400 random pairs of families over 8 variables, the truncated product keeps exactly what truncating the full product keeps; every other product of the full product contains a returned covering term; P(∪ full product) ≤ P(∪ kept) + Σ P(terms) by enumeration of all 256 states; no truncation returns the full product and no terms |
| `zbdd::truncation_is_exact_at_the_cutoff` | FR-34: a product exactly at the cut-off is kept and one ulp above drops it (with the dropped set named); order limits 2 and 0; the empty product survives any cut-off below 1 |
| `reorder::swaps_preserve_functions_and_invariants` | FR-35: 200 random multi-root BDDs of 2–8 variables, 40 random adjacent swaps each; after every swap every root's truth table is unchanged and every structural invariant holds (reference counts equal parent references plus root holds, unique tables hold exactly the live nodes, no redundant or out-of-order node, exact live count, level maps consistent) |
| `reorder::swap_twice_is_identity_in_size` | FR-35: swapping the same pair twice restores the size and the order |
| `reorder::sifting_is_canonical_and_never_grows` | FR-35: on 150 random multi-root BDDs, sifting never grows the BDD; the rebuilt functions keep their truth tables and probabilities (1e-12) under the returned permutation; and the result is canonical — rebuilding each function from its truth table in a fresh manager with the new order gives exactly as many nodes |
| `reorder::sifting_repairs_the_classic_bad_order` | FR-35: (x₁∧x₂) ∨ … ∨ (x₂ₘ₋₁∧x₂ₘ) under the order with all first members first needs 2^(m+1) − 2 nodes; sifting reaches the paired size 2m, m = 2..6 |
| `reorder::reordering_is_deterministic` | FR-35, NFR-1: the same input sifted in two managers (differently seeded hash tables) gives the same permutation and the same arena node for node, 60 cases |
| `reorder::export_without_sifting_is_the_same_graph` | FR-35: copy out and back with no sifting gives the identity permutation, the same size and bit-identical probabilities |
| `prime_implicants_hand_computed` | FR-30: XOR (x¬y, ¬xy), the consensus example x·y + ¬x·z (primes xy, ¬xz and the consensus yz), tautology (the empty product), contradiction (none) |
| `prime_implicants_brute_force` | FR-30: on 400 random functions of up to 6 variables, the primes equal the exhaustive enumeration of all 3ⁿ products (implicant, no removable literal); on the coherent half they equal the minimal cut sets; the truncated construction gives exactly the order ≤ k primes for k = 0..3. A mutant without the set difference fails it |
| `gc_is_invisible` | FR-27: 200 random operation sequences on a collecting BDD and a never-collecting twin (random root subsets, repeated collections): identical probabilities bit for bit, reachable sizes, paths and plans; after each collection children precede parents and the arena holds exactly the live nodes; hash consing still finds kept nodes |
| `remap_of_a_dropped_handle_panics` | FR-27: a handle that was not a root cannot be silently reused after a collection |
| `restrict_is_linear_on_shared_dags` | FR-6, D-14 regression: restrict on a 64-variable XOR chain (2⁶⁴ paths) completes, with the expected function |
| `birnbaum_from_cofactors_matches_restrict` | FR-6: Birnbaum from plan cofactors (the engine's path) equals the restricted-BDD reference on 200 random BDDs; exactly 0 outside the support |
| `prob_plan_matches_recursive_pass_exactly` | FR-20: the flattened probability plan used per Monte Carlo iteration equals the recursive pass bit for bit on 200 random BDDs (AND/OR/XOR/NOT) |
| `uncertainty::normal_quantile_reference_values` | FR-20: AS 241 Φ⁻¹ at 9 points incl. 1e-300, vs SciPy `ndtri`, ≤ 1e-14 relative |
| `uncertainty::ln_gamma_reference_values` | FR-20: Lanczos ln Γ at 7 points vs SciPy `gammaln` |
| `uncertainty::gamma_and_beta_quantile_reference_values` | FR-20: 11 gamma/beta quantiles vs SciPy `gammaincinv`/`betaincinv`, ≤ 1e-11 relative |
| `uncertainty::quantile_round_trips` | FR-20: F(F⁻¹(u)) = u on the smaller tail, 8 u values × 11 shapes, incl. the D-6 family |
| `uncertainty::inversions_converge_over_parameter_families` | FR-20: 20,000 beta and 20,000 gamma inversions over shapes 0.1–10 and means 1e-5–0.8 all converge and round-trip (regression for D-6) |
| `uncertainty::lognormal_mean_and_error_factor` | FR-20: lognormal mean = point value, q95/q50 = EF |
| `uncertainty::inconsistent_point_value_is_refused` | FR-22: mean mismatch, zero lognormal point, inverted uniform refused; the demo beta(1.5, 248.5) at 6.0e-3 accepted |
| `uncertainty::internally_tagged_yaml_parses_and_rejects_unknown_fields` | FR-22: unknown distribution fields and names are parse errors |
| `uncertainty::keyed_uniforms_are_pure_and_distinct` | FR-21: deviates independent of call order and of other keys; distinct per key and seed; strictly inside (0, 1) |
| `uncertainty::keyed_uniforms_look_uniform` | FR-21: χ² over 20 bins (200,000 draws) along iterations and across keys below the 1e-6 critical value; lag-1 correlation < 0.015 |
| `uncertainty::lhs_stratifies_every_quantity` | FR-28: for N from 1 to 4097 and several keys, the stratum map is a permutation of 0..N−1, every deviate lies in its stratum and strictly inside (0, 1) (including the top stratum at N = 2), the permutation is a pure function of (seed, key, N) and differs across keys and seeds |
| `uncertainty::percentile_type7` | FR-20: percentile definition (linear interpolation between order statistics) |

Additionally, `python ci/test_consequence_report.py` verifies FR-18's
pooling and importance arithmetic against a hand-computed two-event-tree
fixture (cut set summed across two sequences, a non-coherent sequence
flagged as untracked, exact expected coverage ratio), a prime-implicant
fixture (a product with a negated event pooled as its own entry, a prime
and a cut set with the same events pooled together, the negated event
absent from the importance table, a sequence with primes no longer
untracked, the JSON splitting events and negated events), and, end to
end, a generated non-coherent model quantified with
`quantify.py --prime-implicants` leaving no CD sequence untracked. This is a Python
tooling test, not part of the engine-crate count above.

`python ci/test_importance.py` verifies FR-24's cross-tree aggregation
(`ci/importance.py`) against a hand-computed two-event-tree fixture: the
engine's unit-test tree plus a tree over a third event, model-wide F,
F(x=1), F(x=0) and all four measures for each event (trees that do not
depend on an event contribute their F unchanged), the FV ranking, the
same answer by metric and by end-state set, infinite RRW and F = 0 as
undefined, and refusal (None) when any tree was quantified without
importance, so a partial model-wide figure is never printed.

`python ci/test_appendix.py` verifies FR-32 on the demo model (point and
sampled results) and four harness models (CCF groups, house events,
non-coherent logic, a transfer to a transfer-only tree) by parsing the
generated tables: every parameter, basic event, CCF group, house event,
sequence and gate exactly once; every basic-event probability equal to
the engine's value, every sequence frequency and metric to the results,
every CCF Q_k to the engine's combination-event probability; provenance
verbatim; identical output under three hash seeds (66 checks). An
appendix showing probabilities off by 1e-4 fails it.

`python ci/test_importance_uncertainty.py` verifies FR-37 (25 checks).
On one tree (the demo), the combination of `ci/importance.py` reproduces
the engine's own importance-uncertainty summaries bit for bit. On six
two-tree models — a harness-generated uncertain case plus a second tree
over its first functional event only, with its own lognormal initiator —
quantified by `quantify.py --samples 20000 --importance-uncertainty 4`:
the combined events are exactly each metric's model-wide top 4 by point
FV; every combined draw equals the per-iteration sum over the trees,
recomputed in the test (the second tree's metric draw standing in for 18
event rows it does not depend on); and the Monte Carlo means of all 46
model-wide F(x=1) and F(x=0) lie within 6 standard errors of their exact
expectations E[f_IE,1]·E[P_1(CD | x = v)] + E[f_IE,2]·E[P_2(CD | x = v)]
from the harness's exact-expectation oracle (a constant draw, such as
F(x=0) = 0, compared to rounding). The PR comment (`ci/compare.py`) shows
no importance-uncertainty section for unchanged results, and, when the
second initiator is raised tenfold, exactly the moved events with the
combiner's means and percentiles. Incomplete inputs are refused, results
without draws give nothing, and five misuses of the flags fail loudly.
**Negative controls:** a tree not depending on the event contributing 0
instead of its metric draw fails 8 checks; the last tree dropped from the
sums, 18; the completeness check removed, 1; the engine's two draw arrays
exchanged, 33; the selection taken from one tree's ranking instead of the
model-wide one, 6; the PR comment listing every event, or none — 1 each.

`python ci/test_ccf_uncertainty.py` verifies FR-36 against exact moments
(31 checks). For a tree over one group (all members failed, or
k of n), P(top) is expanded symbolically into a polynomial in the
multiplicity coefficients, so every raw moment E[P^j] (j ≤ 4) is a sum of
Dirichlet moments E[Π c_k^m_k] — closed form for staggered coefficients
(rising factorials), and for non-staggered ones a one-dimensional
integral (with alpha = G / Σ G the normalisation cancels:
E[Π G_k^m_k / (Σ j G_j)^M] = Π (a_k)_(m_k)/Γ(M) · ∫ t^(M−1) Π (1 + j t)^−(a_j+m_j) dt),
integrated by the trapezoid rule on a log grid and self-checked against
the closed form with every weight 1 (agreement ~1e-15). Four groups —
alpha 3 staggered, alpha 3 non-staggered (2 of 3), alpha 4 staggered with
concentration 4, beta 2 — each with 20,000 draws: Monte Carlo mean and
sample variance within 6 standard errors of the exact mean and variance
(the variance's standard error from the exact fourth central moment;
observed 0.1–2.0), the sampled quantities exactly the non-zero factors'
keys, point results byte-identical with and without the block, and four
malformed blocks refused by the engine.

`python ci/test_reorder.py` verifies FR-35 on the demo model: every
fault tree and the event tree quantified with reordering forced at every
safe point, from both static orders, gives the default P(top), sequence
frequencies, metrics, Birnbaum and importance conditional frequencies
within 1e-12 and identical cut-set sets; reordering happens (reported by
`--gc-stats`) in 4 of 6 fault-tree runs — FT-RPS is too small
to have anything live at a safe point — and on the event tree's rows;
three forced runs are byte-identical; malformed thresholds are refused.
For FR-38 it also requires `--compile shared` and `per-row` to give
byte-identical demo output, and results equal within 1e-12 with the same
cut sets when collection and reordering are forced (the shared compiler
then keeps its sifted order from row to row); a bad mode is refused
(17 checks).

`python ci/test_expand.py` verifies FR-41 (23 checks): a fixture type
(two failure modes, one with an event-level lognormal) and an instance
file (two components, one with a data override and its own provenance)
expand to a hand-written golden text byte for byte; 2,011 floats over 600
orders of magnitude plus edge values (0, 1e-2, 1e4, 5e-324, the largest
double) are written in analyst notation (`1.2e-3`, `3.0e-5`, `1.5e+4`)
and read back as the identical float; the expanded model validates and
the engine quantifies it to (2.0e-3)²; `--check` passes when up to date
and fails, naming the file and showing the literal diff, on a hand edit,
a missing file, a template change not yet expanded, an orphaned generated
file; `expand` writes a template change into every instance and refuses
to overwrite a file without the header; nine malformed inputs are
refused (two templates for one output, an unknown type, a data override
without provenance, an output outside `basic-events/`, an unknown key, a
duplicate type, a bad component id, a hand-written event also generated,
the stripped header); expansion is idempotent and byte-identical under
three hash seeds; the demo's templates are up to date and `canopy expand`
equals the script. **Negative controls** (expander mutated): overrides
ignored — 2 failed checks; the scientific-notation dot dropped (`3e-5`,
which YAML reads as a string) — 17, the expander's own read-back check
refusing to write every such file; the exponent sign dropped — 2;
`--check` comparing existence only — 3; hand-written files overwritten —
1; orphans ignored — 1. The demo's ECCS and RHR pump files were converted
to generated files (the ECCS test-and-maintenance event moved, verbatim,
to a hand-written `ecc-pumps-tm.yaml`): every engine output (the three
fault trees, the event tree, 2,000 Monte Carlo draws), the `quantify.py`
results and the report appendix are byte-identical before and after, and
the RHR file's literal diff is its two-line GENERATED header.

`python ci/test_truncated_pipeline.py` verifies FR-42 (115 checks).
`ci/bounds.py`: over 4,000 values across 600 orders of magnitude, a
printed lower bound is never above the value and an upper bound never
below it (beyond the 1e-12 tolerance), one unit apart at most; a point
value prints exactly as before (`f"{v:.4e}"`); floating-point noise
(`2.5e-6 − 1e-6` = 1.5000000000000002e-06) is not rounded outward, a real
excess of 1e-9 is; totals over mixed exact/truncated trees.
`quantify.py --truncated` on the demo at cut-offs 1e-15, 1e-9, 1e-7 and
1e-5: every sequence frequency and the CDF of the exact run lie within
the bounds, the partition bounds bracket 1, cut-off 1e-15 reproduces the
exact values to 1e-12, every named configuration is quantified truncated
and contains its exact value, `--order-limit` reaches the engine; three
refusals. The partition check on bounds, fed by a fake engine: bounds
summing to [0.9, 1.1] pass, [0.4, 0.99] and [1.01, 1.2] fail, a tree
with house overrides is only noted, a transfer's expansions overlapping
the row pass and missing it fail. `compare.py`: the change cell against
hand-computed strings (base [1.0e-6, 1.2e-6], head [2.0e-6, 2.5e-6]:
`🔺 +8.000e-07 to +1.500e-06 (×1.66–2.50)`; a decrease; a straddle, with
no arrow; identical bounds, and bounds 1e-12 apart, "—" but 1e-6 apart
not; new; an exact base; a base that may be zero, with no ratio), and
2,000 random interval pairs with true values
inside them: the printed change and ratio intervals always contain the
true change and ratio, and an arrow appears only when the whole interval
is on one side; the truncated report's header, metric row, notes and
cut-set caveat; a mixed exact/truncated report, which at cut-off 1e-7
lists no cut-set change (the same sets on both paths, D-20). The
consequence report at 1e-7 and 1e-5: total bounds equal to the sums of
the qualifying rows' bounds, no point total, every share exactly
f / upper .. f / lower, the coverage bounds, the rows with nothing
retained (SEQ-SLOCA-02 at 1e-5) listed. The appendix and the viewer's
data: intervals where values were; the viewer's metric summed over two
event trees (D-21); its diff of bounds (identical results: no change; a
different cut-off: exactly the rows whose bounds moved; an exact base
against a truncated head). `canopy quantify --truncated` equals the
script byte for byte, `canopy delta --truncated` reports bounds, and
`--order-limit` without `--truncated` is refused. The RiskSpectrum
cross-check, which compares values within a tolerance, refuses truncated
results (`test_import_riskspectrum.py`).
**Negative controls** (tooling mutated): the change interval computed
as [L_h − L_b, U_h − U_b] — 5 failed checks; bounds printed to nearest —
7; the partition check skipped on bounds — 2; the viewer's metric taken
from the first event tree (D-21 reverted) — 1; shares over the lower
bound only — 4; the appendix printing lower bounds as values — 4; a
mixed report treated as exact — 1; bound changes compared for exact
equality instead of within 1e-9 — 1. The page's rendering of bounds was
checked by hand in a browser (header, sequence cards, details, diff
block). Exact results are unaffected: on the demo, the delta report
(with configurations), the consequence report (text and JSON) and the
appendix are byte-identical to the previous tools' output, and the
viewer's embedded data differs only in its metrics entry (now model-wide,
without the per-tree importance rows the page never read).

`python ci/test_house_cache.py` verifies FR-43 (11 checks) on a
hand-computed tree: GT-P = A ∨ GT-Q, GT-Q = B ∧ HE-X, GT-R = B ∨ C (0.1,
0.2, 0.3; initiator 1e-2 /yr; HE-X default false), FE-1 on GT-P, FE-2 on
GT-R; rows (both succeed, X = true) 0.504, (FE-2 fails, no override: X
back to false) ¬A(B ∨ C) = 0.396 — a GT-P kept from the first row would
give 0.216 — and (FE-1 fails, X = false restated) A = 0.1; CDF 4.96e-3;
cut sets {B}, {C} and {A}; per row 3, 5, 5 gates compiled with 1 cached
gate dropped (GT-P, which names no house event itself) and 1 kept (GT-R),
against 3 + 3 + 2 = 8 with a fresh compiler per row; identical results
per row, with collection forced, and with reordering forced. Truncated
(FR-49, now 13 checks): at cut-off 0 every row exact under its own house
values, with 5 gates built (GT-R once, GT-P and GT-Q once per value of
X), where a memo per house configuration builds 8.

`python ci/test_multi_tree.py` verifies FR-44 (23 checks) on two
hand-computed event trees over shared gates (GT-P = A ∨ GT-Q, GT-Q =
B ∧ HE-X, GT-R = B ∨ C; 0.1/0.2/0.3): ET-1 (1e-2 /yr) rows 0.504, 0.396,
0.28 (X true), CDF 6.76e-3; ET-2 (1e-3 /yr) rows 0.1, 0.216 (X true),
0.504, CDF 3.16e-4 — ET-1 ends with X true and ET-2 begins without an
override, so a house value carried from one tree to the next would give
0.28 for ET-2's first row; in one process 13 gates compiled, 9 dropped
and 5 kept on house changes, against 7 + 7 in two; each tree's results
in one process equal to its own process — byte for byte for point
results, with collection forced, per row and truncated, to 1e-12 for
Monte Carlo and importance draws; five refusals; `quantify.py
--one-process` equal to the default with configurations,
`--importance-uncertainty` and `--truncated`.

`python ci/test_viz_diff.py` verifies FR-40, FR-45 and FR-48 (20 checks)
on a synthetic base model and a head derived from it by twenty-three
edits covering every entity kind and every status (a probability, a
label, a provenance block, a house default, a fault-tree label, a gate
formula, a functional-event label, a sequence end state, a parameter's
value and its uncertainty, a CCF group's factors, a configuration's
house-event overrides; an event, a second event, a house event, a gate, a
parameter, a CCF group and a configuration added; an event, a house
event, a gate, a parameter and a configuration removed): the diff embedded in the page is exactly
those entries (kind, id, status, changed fields) plus the two basic events
whose engine probability the parameter and factor changes moved (members
of the changed group, whose total is the changed parameter) and the
sequences whose end state or frequency changed, nothing else; each
parameter's users (basic events and CCF groups) and each event's
parameters and CCF groups are the fixture's; changed
and removed entries carry the base model's values; sequence frequencies
and the metric are the two results files' values; a relative frequency
change of 1e-12 is not flagged and 1e-6 is; with results on one side
only, probabilities, frequencies and metrics are not compared and two
notes say so, while structural changes are still reported; identical
models give an empty diff; without `--base` the page carries no diff and
the same model data; three hash seeds give byte-identical pages; and
`--base-results` without `--base` is refused. `ci/test_cli.py` checks
`canopy viz --base` byte-identical to the builder and `canopy delta
--viewer` end to end (an uncommitted probability change appears as
exactly that event's `p` and a changed CDF). **Negative controls**
(builder mutated): removals not detected — 3 failed checks; the 1e-9
threshold dropped — 1; one-sided results compared anyway — 1; sequence
frequencies not compared — 3; base values not carried — 2; for FR-45, a
parameter's uncertainty not compared — 3; CCF groups not diffed — 4; CCF
totals left out of a parameter's users — 1; parameter references found at
the top level only — 1; for FR-48, a configuration's house-event
overrides not compared — 3; configurations not diffed — 3. The page's
JavaScript is not run in CI (no browser there); it was checked by hand in
a browser on the demo with five edits and in reverse: 11 changes listed,
rings and badges on the changed gate, the edited and the added event and
all four sequences (frequency deltas +49.99% to +192.23%), the header's
CDF 2.208e-8 → 6.220e-8 (+181.68%), a gate's base formula struck through
above the head's, a removed event opening its base definition, and no
console error.

`python ci/test_truncation.py` verifies FR-34, FR-39, FR-46 and FR-47 on
hand-computed fixtures (67 checks). The sum bounds below are checked
under `--upper-budget 0`; FR-46's defaults beside them: D ∨ AB ∨ AC with P = 0.1/0.2/0.01/0.05 — at cut-off 5e-3
retained {D}, {A,B}, lower 0.069 (the union, not the rare-event sum
0.07), bound 0.001, upper 0.070 around the exact 0.06976 (FR-46: the
union D ∪ AB ∪ AC is the whole function, upper = exact 0.06976); a cut set
exactly at the cut-off (0.1 · 0.2 against 0.02) kept; at 0.0201 the bound
P(AB) + P(C) = 0.03, because C alone is below the cut-off and stands for
{A,C} — and over budgets 0 to 39 the upper bound takes exactly the
values 0.08 (sum), 0.079 = P(D ∪ AB) + P(C) (hybrid, split at 0.02) and
0.07831 = P(D ∪ AB ∪ C) (union), never rising with the budget; order
limit 1 bound 0.021 (FR-46: upper = exact); cut-off 0 exact with a zero
bound (method `exact`); cut-off 0.9 nothing retained, lower 0; a 2-of-3
vote (0.1/0.2/0.3) at 0.025 bounded by [0.084, 0.104] around 0.098
(FR-46: upper = exact 0.098); `--upper-budget` refused without
`--truncated` or with a non-number; relative cut-offs (FR-47) on the
first tree — R = 0.5: estimation at 0.005 (0.5 retains nothing),
reference 0.069, R × L = 0.0345 above the estimation cut-off, so that
pass is kept: cut-off 0.005, {D} and {A,B}; R = 0.1: estimation at
0.001, reference = exact 0.06976, kept: all three; R = 0.01: estimation
at 0.01, reference 0.069, a second pass at 6.9e-4: all three — the text
report stating it, five refusals and the refusal on an event tree, and a
top that is always false giving cut-off 0 and an exact zero; house events default and
overridden; a tautology giving the empty cut set with P = 1. Refused:
non-coherent logic, event trees, `--samples`, `--prime-implicants`, and
cut-offs `abc`, `1`, `1.5`, `-0.1` or missing. The JSON has no
`probability` field. Event trees (FR-39): two functional events sharing
an event (A∨B, B∨C at 0.1/0.02/0.3, initiator 1e-2 /yr), at cut-off 0.05 —
sequence (FE1 ok, FE2 fails) in 1e-2 × [0.25, 0.32] around 0.2646 (L_F =
P(C) = 0.3, U_F = 0.32, U_G = 0.05 from the lost terms {B} and {A,C});
(FE1 fails) in [0.10, 0.12] around 0.118; (all succeed) in [0.61, 0.63]
around 0.6174; CDF in [3.5e-3, 4.4e-3] (FR-46: U_F = P(C ∪ B) = 0.314
and U_G = P(B ∪ AC) = 0.0494 give [0.2506, 0.314]; [0.10, 0.118];
[0.6174, 0.63]; CDF [3.506e-3, 4.32e-3]; partition [0.968, 1.062];
each side's method reported); the retained failure-logic cut
sets {C}, {A} and — retained but not listed, the all-success row ending
in `OK` (D-20) — the empty set; the probability bounds equal to these and
the partition bounds [0.96, 1.07] (FR-42); every row exact at cut-off 0; a
per-sequence house override honoured (0.118 with it, 0.1 without) at
cut-offs 0 and 0.05 (at 0.05, [0.10, 0.118] by FR-46); a non-coherent functional event refused by name.

`python ci/test_configurations.py` verifies FR-31: every configuration
of the demo model plus an added parameter configuration, quantified by
`quantify.py --configurations`, gives output identical to quantifying a
copy of the model with the house-event defaults and parameter values
edited accordingly; BASE equals the base case; `compare.py` shows
unchanged configurations as neutral (TRAIN-A-OOS: ×43.5 the base case)
and reports a configuration-only change instead of calling the delta
neutral; unknown, negative and `--samples`-combined `--param` overrides
are refused. `test_validate.py` has two configuration lint cases.

`python ci/test_sampling.py` verifies FR-28 end to end on a tree whose
top event carries a uniform distribution, so each draw can be placed in
its stratum: with LHS, N = 1000 draws fall one per stratum and the mean
is within the deterministic bound w/(2N) of the true mean (simple random
sampling at the same N is not stratified); for both layouts a rerun is
byte-identical, an unrelated added quantity leaves the draws unchanged
and another seed changes them; `compare.py` pairs lhs with lhs and
refuses to pair srs with lhs; `--sampling` without `--samples` is
refused.

`python ci/test_units.py` verifies FR-25 end to end: for all 168
combinations of the six units over every quantity group (probability,
the three rate models, `rate-mission` with the rate taken from a
parameter, CCF totals inline and from a parameter, initiating events), a
minimal model is written and the validator must report exactly one error
naming the field, and the engine must refuse to load, exactly when a
hand-written table (independent of both implementations) says the
combination is invalid; on the 15 valid ones the engine's P(top) must
equal the failure model's closed form to 1e-12, and the viewer builder
must show the engine's `basic_event_probabilities` value exactly when
given results and its own closed form within 1e-15 without (all four
failure models; the viewer previously showed nothing for
`rate-periodic-test` and a CCF member's pre-expansion value; an old
viewer fails these checks on every valid case). Negative controls: with
the rule disabled in the engine, or in the validator, all 153 invalid
combinations are reported accepted.

`python ci/test_cli.py` verifies FR-26: every subcommand's output byte
for byte against the underlying tool (validate, quantify with and without
samples, quantify `--target` passing engine flags, report by metric and
end state, compare, viz), exit codes propagated (a broken model fails
`canopy validate`, an unknown engine target fails `canopy quantify`),
refusal of stray arguments, and `canopy delta` end to end in a throwaway
git repository holding the demo model: neutral against an unchanged HEAD,
an uncommitted change and a committed one (`--base HEAD~1`) reported as a
CDF increase with re-ranking, the same through a symlinked path (anomaly
D-12), an unknown ref refused, and the base worktree always removed.
`canopy verify` is exercised by running it: it is how the commit
introducing it was verified. `ci/test_consequence_report.py` now also runs
the report under six hash seeds on a fixture of tied events and requires
one output (anomaly D-11; the previous code gave six).

`python ci/test_transfers.py` verifies FR-11's transfer rules against a
hand-computed fixture run through the engine, the validator,
`quantify.py` and the other tools: two trees sharing an event, with the
transferring row's end state deliberately mapped to CDF. Exact
expansions (M2>T1 = A ∧ ¬(A ∨ B) = 0 exactly, where multiplying
separately quantified trees gives 0.072; 7e-4 and 3e-4 /yr), CDF 7e-4 (not
1.7e-3), partition over the tree's own rows, the expansions summing to the
transfer row, delete-term cut sets spanning both hops, BDD-exact
importance through the transfer (FV of C = −3/7), accumulated house
overrides and a later hop winning, one gate compiled under two house
configurations in the same chain (a stale gate cache would give 0 for a
7e-3 row), an unfollowed transfer counted nowhere (the D-10 regression),
a nested transfer, a transfer cycle refused by engine, validator and
`quantify.py`, standalone refusal of a transfer-only tree, an unreachable
transfer-only tree warned about, Monte Carlo bookkeeping through the
transfer (per-iteration partition, expansions = transfer row, metric
draws over the aggregated rows, E[CDF] against its closed form), and the
viewer builder, MEF exporter and consequence report accepting a
transfer-only tree. Run against the previous engine it fails, including
the D-10 section; against three mutant engines (transfer rows counted, no
house accumulation, gate cache kept across house changes) it fails 14, 6
and 4 checks respectively.

`python ci/test_import_riskspectrum.py` verifies FR-19 (13 test groups,
run in CI after the engine build): hand-computed checks of the MGL→alpha
relations (m = 3, ρ = 0.1/0.5 → α = 2.7/2.825, 0.075/2.825, 0.05/2.825;
m = 2 reducing to the beta-factor split), the periodic-test closed form
against the engine's, the id grammar (stability, collision suffixing),
the Tested-model variants (idealized / `q_mean` point value / idealized
with warning), and each refusal rule (exchange events, BC-forced basic
events, frequency events in fault trees, MGL without the flag, >8-member
groups, duplicate sequence paths) with its `--allow-unsupported`
downgrade. The round-trip leg converts `ci/fixtures/riskspectrum-demo/`
— the demo model written as a RiskSpectrum table export with the same
record ids — and requires: validator clean; byte-identical output on a
second run; every sequence frequency, every risk metric (CDF
2.208173e-8 /yr), every sequence and fault-tree cut set, and the
`HE-ECC-TRAIN-A-OOS=true` configuration result equal to `model/`'s to
1e-12 relative; and 2,000 Monte Carlo CDF draws **identical** to
`model/`'s, over the same four uncertain quantities (FR-21: distributions
are carried under the same IDs, so the keyed draws coincide). Two groups
check FR-22 distribution placement: a rate model's distribution lands on
its inline rate, a mean-inconsistent beta is dropped with a warning, a
CCF member's distribution is dropped in favour of the parameter's, and
members' common distribution moves to the group total when the total is
derived from them. A second leg runs `ci/crosscheck_rs.py` on the converted
model against RiskSpectrum-style result tables generated from `model/`
at 6 significant digits (`ci/fixtures/riskspectrum-demo-results/`):
PASS at 1e-5 relative, and FAIL — with the finding named — when a
sequence frequency is perturbed by 1 % or a CCF event mapping is
removed. The fixture is written to the table contract, not produced by
RiskSpectrum (§9).

`python ci/test_import_saphire.py` verifies FR-71 (64 checks, run in CI
after the engine build). The fixtures are a MAR-D project written by hand
from the published layouts (NUREG/CR-6952 Vol. 7, Appendix B): two fault
trees, one transferring into the other, over seven basic events covering
all four calculation types, a house event and all four uncertainty codes.
The checks are of three kinds. First the mapping: each calculation type on
its Canopy failure model with its units, each uncertainty code with the
parameters MAR-D's single value implies and that the test derives by hand
(beta alpha = 1.5 from b = 248.5 at a mean of 6e-3; uniform [0, 2e-2] from
a mean of 1e-2), a distribution on a rate staying on the rate, the gate
types (AND, OR, 2/2 as an AND, 2/3 as an `atleast`, NAND as a `not`, a
one-input gate as a bare reference, CONT continuing the gate above), the
transfer as a reference to the other tree's top gate, the top gate found
by reference rather than by position, labels with commas in them, external
IDs and the model ID from `.FAD`. Then the result: the import passes
`ci/validate.py` and the engine quantifies it to 1.931230e-8, the value
computed in the test from the four closed forms. Then the refusals: 30
malformed or unsupported records, each required to fail with its own
message — an event-tree or sequence file in the export, six unsupported
calculation types, three unsupported distributions, a lognormal error
factor of 1, a beta on a mean of 1, a uniform upper below its mean, a
probability above 1, a value that is not a number, a missing mission time,
a record with the version 6 column, a duplicate event, a record before its
header, a TBL gate, an unknown gate type, a transfer out of the export, a
transfer to its own tree, a gate name in two trees, a gate defined twice, a
tree with two top gates, an unknown input, a k/n count mismatch, a repeated
input, a misplaced CONT, and four export refusals. The round trip
(`ci/export_saphire.py`) is required to be a fixed point after one cycle,
byte for byte in both the MAR-D files and the Canopy model. Eight mutants
of the importer were written and all eight are caught (a calculation type
on the wrong failure model, the beta denominator, the uniform lower end
point, the top-gate rule, an unpatched transfer, an unchecked CONT, an
event-tree file ignored rather than refused, a wrong time unit).

The gap this leg does **not** close is stated in §9 and in
`docs/saphire-import.md`: the fixtures are written from the format
specification, not exported by SAPHIRE, and no imported model has been
quantified side by side with SAPHIRE. Until a real `.FTL`/`.BEI` pair has
been through it, the evidence is of self-consistency, not of agreement
between the two codes.

### 4.3 Numerical methods documentation

The algorithms are documented in `docs/quantification.md` and
`docs/architecture.md`: hash-consed ROBDD with memoized apply; exact
probability by one memoized Shannon pass; minimal cut sets by Rauzy's
minimal-solutions transform with the ⊘ subsumption operator; CCF
per-multiplicity formulas with their NUREG/CR-5485 provenance; the
delete-term convention for sequence cut sets; the success-branch negation
that makes sequence frequencies exact. Uncertainty propagation
(FR-20–FR-23) is documented in `docs/quantification.md`, "Uncertainty
propagation": distribution parameterizations, keyed random numbers,
inverse-CDF sampling, special-function algorithms (AS 241; Lanczos ln Γ;
series/Lentz incomplete gamma and beta; safeguarded Newton on the
logarithm of the smaller tail), percentile definition, and the
refusal rules. Consequence-level importance (FR-24) is documented in
`docs/quantification.md`, "Consequence-level importance": the multilinear
identity that makes cofactor frequencies exact across sequences and event
trees, the cofactor pass over the flat plan, the measure definitions and
what they do and do not mean (negative FV and RAW < 1 where success
branches or transfers matter; per expanded event; point values).

---

## 5. Validation

Seven independent legs. "Independent" is meant literally: each leg uses
either a different implementation, a different algorithm, or a different
authorship lineage than the engine under test.

### 5.1 Brute-force truth-table oracle (demo model)

The full demonstration model (13 basic events pre-CCF) was evaluated by
exhaustive enumeration of all 2ⁿ basic-event states in an independent
Python implementation sharing no code with the engine. Every sequence
frequency matched to all displayed digits, before CCF
(CDF 9.427364e-9 /yr) and after CCF with an independent expansion
(CDF 2.208173e-8 /yr), and Σ P(sequence) = 1.000000000000. Validates
FR-4/9/10/11/12/13 on the demo model.

### 5.2 Randomized property harness (every PR, blocking)

`ci/property_test.py` generates random models — gate DAGs with
and/or/vote/NOT/XOR, house events, CCF groups (both testing conventions),
event trees over shared logic including bypass patterns — and checks the
engine against a brute-force oracle with its own independent CCF
expansion. Per case: validator acceptance; exact P(top); coherence-flag
correctness; **exact set equality** of minimal cut sets including the
empty-set convention; cut-probability agreement; Birnbaum spot checks;
every sequence frequency; sequence cut sets per the delete-term
convention; refusal of cut sets on non-coherent sequences; partition;
CDF aggregation. Tolerance: 1e-9 relative.

Evidence at v0.1.0: 180 cases across three seeds during bring-up, all
passing after the defects of §7 were resolved; 60 cases at a fixed seed
run on every PR since. Failing cases are preserved on disk for
reproduction. Validates FR-4 through FR-13 across the input space, not
just chosen examples.

**Uncertainty stage (FR-20/21/22).** Each case's logic is re-issued with
random distributions from a separate random stream (so the logic of case
*i* is unchanged from earlier harness versions): 1–3 shared parameters,
and per basic event a parameter reference, an inline distribution, an
event-level distribution or a constant; a parameter, inline or constant
CCF total; a lognormal or constant initiator frequency; all four
distribution families. The oracle computes the **exact expectation** of
P(top), of every sequence frequency and of CDF independently of the
engine: each basic-event probability is c·X for at most one random
quantity X (c = 1, or the CCF coefficient of its multiplicity), so each
truth-table state's weight is a polynomial in every X, whose expectation
follows from the closed-form raw moments E[Xʲ] of the four families.
Shared parameters therefore enter as E[X²], E[X³], … — the oracle checks
state-of-knowledge correlation exactly, not approximately. The engine's
sampled mean (N = 20,000) must lie within 6 standard errors of the exact
expectation. Also per case: validator acceptance of the variant, no
clamping (the generator keeps P(X > 1) negligible, which keeps the
expectation exact), per-iteration partition Σ draws(sequence) = draw(IE)
to 1e-9, CDF draws equal to the left-fold sum of CD-sequence draws, and a
byte-identical rerun.

Evidence: 180/180 cases across seeds 20260708, 424242 and 7. For the CI
seed: 363 exact-expectation checks, 283 of them on quantities with
non-zero variance, with 145 basic events sharing a parameter with at
least one other event. **Negative control:** an engine mutated to sample
each event's parameter independently (keys `PAR-X@BE-Y`, i.e. no
state-of-knowledge correlation) fails 10 of the 60 CI cases on exact
expectations — the stage detects the error that matters most. The stage
found anomalies D-6 and D-8 (§7).

**Transfer stage (FR-11, FR-12).** From a third random stream (so the
logic of case *i* is unchanged), each case gains a second event tree
ET-TEST2 over the case's gates (1–2 functional events, a random exact
partition with bypass), with or without its own initiating event, and one
random sequence of ET-TEST transfers to it, keeping its end state (CD in
most cases, so a counted transfer row would show). When the case has a
house event, per-sequence overrides flip it on the transferring row
and/or on a target row, and the target's tops favour gates that depend on
it and gates ET-TEST also uses. The oracle enumerates states once and
evaluates each hop with its accumulated house values. Checked: validator
acceptance; the row list and order; every row's frequency (1e-9
relative), end state and `transfer_path`; delete-term cut sets across
hops (exact set equality; none on non-coherent logic); the followed row's
expansion sum, probability and override flag; the partition over own
rows; CDF over the aggregated rows; every end-state group's importance
(the §5.2 comparator); ET-TEST2 standalone (refused without an
initiator, else every frequency); `quantify.py`'s tree selection; and
Monte Carlo bookkeeping (per-iteration partition, expansions = transfer
row, CDF draws = left fold of the aggregated CD rows). Evidence for the
CI seed: 60/60 cases, 155 expansion rows, 46 transferring rows with end
state CD, 10 with overrides on the transferring row and 5 on a target
row, 32 targets with their own initiator. **Negative controls:** an
engine counting transfer rows fails 46 of 60 cases; engines without house
accumulation or keeping the gate cache across house changes fail only 3
and 2 of 60 (the conditions need a house event that matters in both
trees), which is why those two rules also have deterministic
hand-computed tests (above).

**Prime implicants (FR-30).** For every case the fault tree is
quantified with `--prime-implicants` and the product set must equal the
oracle's primes, computed independently by Quine–McCluskey from the true
minterms (supports of up to 12 events); with `--order-limit 2` it must
equal their order ≤ 2 subset (so the truncated construction is checked),
each listed probability must equal Π p · Π (1 − p), and on coherent trees
the primes must equal the minimal cut sets. Evidence for the CI seed:
60/60; 56 cases checked against the oracle (28 non-coherent), 157 primes,
34 of them with negated events; 4 cases above the support limit.
The event tree is quantified with `--prime-implicants` too, and every
non-OK sequence with non-coherent failure logic must list exactly the
oracle's primes of that logic, with frequencies f_IE · Π p · Π (1 − p):
97 such sequences, 283 primes (90 with negated events) at the CI seed.
**Negative control:** an engine without the set difference in the
recursion fails all 60 cases.

**Importance under uncertainty (FR-29).** Each uncertainty variant's
event tree is also quantified with `--importance-uncertainty 100` (every
event of the CDF importance list), and for every event the sampled means
of F(x=1) and F(x=0) must lie within 6 standard errors of their exact
expectations E[f_IE]·E[P(CD | x = v)], computed by the oracle with x held
at v and its own probability factor left out (so shared parameters enter
as the exact polynomial moments, as for the other expectations). Evidence
for the CI seed: 60/60 cases, 674 exact-expectation checks (337 event
rows × F(x=1), F(x=0)). **Negative control:** an engine
that swaps the two cofactors fails 54 of 60 cases (532 mismatches).

**LHS in the uncertainty stage (FR-28).** Each uncertainty variant is
also quantified with `--sampling lhs` at the same N and seed, and the
same exact expectations must hold (P(top), every sequence, CDF; the
reported simple-random standard error bounds the LHS error up to
N/(N−1)), with the per-iteration partition. Evidence: 60/60 at the CI
seed. **Negative control:** an engine whose stratum permutation is the
identity (all quantities move through their strata in lockstep — a hidden
comonotone correlation) fails 43 of 60 cases on exact expectations.

**Garbage-collection stage (FR-27).** For every case, the fault tree
and the event tree (cut sets included) and the transfer variant's event
tree (house overrides, which clear the gate cache) are quantified twice —
collection disabled and collection forced at every safe point
(`--gc-threshold 1`) — and the JSON must be byte-identical apart from the
arena size. Evidence: 180 identity checks per 60-case run, all passing.
**Negative controls:** four engines with realistic collection bugs — an
accumulator not pinned across an operand's compilation, memo caches
surviving a collection, survivors compacted out of order, the event-tree
conjunction held outside the pinned stack — fail 34, 43, 36 and 49 of 60
cases.

**Order stage (FR-33).** Every case's fault tree and event tree, and
the transfer variant's event tree, are quantified with the default and
with the reverse-DFS variable order (`--order rdfs`), cut sets and prime
implicants included: probabilities, sequence frequencies and metrics must
agree within 1e-12 relative, cut-set and prime-implicant sets must be
identical (each probability within 1e-12), Birnbaum and the importance
conditional frequencies within rounding. 42 of the 60 CI-seed fault
trees get a different BDD under the reverse order, so the stage compares
genuinely different diagrams of the same function. Evidence: 60/60.
Since D-17 the reorder stage below also requires three runs of `--order
rdfs` to be byte-identical (reproducibility, not just agreement).

**Uncertain CCF factors (FR-36).** The uncertainty variant of a case with
a CCF group gets `factor_uncertainty` with probability 0.6 (concentration
uniform in [2, 60]); the exact-expectation oracle then expands the
group's events jointly as a polynomial in (Q_t, c_1..c_n) — the events of
multiplicity k contribute (c_k Q_t)^f (1 − c_k Q_t)^s — merges its Q_t
part with Q_t's other uses, and takes E[Π c_k^m_k] from the same exact
Dirichlet moments as `test_ccf_uncertainty.py`; every Monte Carlo check
of the stage (P(top), sequences, CDF, importance under uncertainty, LHS)
then covers sampled factors. Evidence (CI seed): 18 cases with
uncertain factors (9 staggered, 9 non-staggered; group
sizes 2 (10), 3 (4), 4 (4)); 60/60. **Negative controls** (engines mutated one at a
time; the moment test, and the uncertainty stage alone on those cases):
gamma shape without the factor (concentration only) — moment test
fails, stage 14 of 18; factors normalised by the largest deviate instead
of the sum — fails, 7 of 18; one key for every factor (comonotone
deviates) — fails, 14 of 18; coefficients not recomputed from the draw
— fails (variance 0), 3 of 18 (a wrong mean shows only through products of coefficients); the staggered formula used for sampled
non-staggered groups — fails, 7 of 18. Unmutated: 0. Models without
the block are unaffected: 93 of 93 outputs (demo and generated CCF
models, point and Monte Carlo, simple random and LHS) byte-identical to
the previous engine.

**Event-tree truncation stage (FR-39).** Every case's event tree whose
rows use only coherent functional events is quantified with
`--truncated` at cut-off 0, near the middle and near the top of its
sequences' failure-logic cut-set probabilities, and at cut-off 0 with
order limit 1. Against the oracle (enumerated): each row's frequency
bounds contain f_IE · P(row); its retained cut sets are exactly the
oracle's minimal cut sets of the conjunction of its failed tops with
P ≥ cut-off (and order ≤ 1); the failure-logic lower bound is the
probability of their union and the bounds contain P(F); the
failure-and-success bounds contain P(F ∧ ∨ S); the metric bounds contain
the exact CDF; cut-off 0 without a limit is exact (to the rounding of
P(F) − P(G)); no point frequency is reported. Trees using a non-coherent
functional event must be refused. The transfer variant is checked
against the engine's exact row frequencies (themselves checked against
the oracle by the transfer stage): every row followed, exact at cut-off
0, contained at 1e-6. Each run is repeated with `--upper-budget 0`:
every row's interval, and each side's upper bound, lies within the sum
bounds' (FR-46; 225 of the 412 rows are strictly narrower). Both check the partition bounds (FR-42): each
row's probability bounds contain its exact probability and, times f_IE,
give its frequency bounds bit for bit; the reported sums are the left
folds of the tree's own rows' bounds and bracket 1; each followed row
repeats its bounds and its expansions' summed bounds contain its exact
probability; an `OK` row lists no cut set (D-20), while its failure-logic
retained count still matches the oracle. Evidence (CI seed): 27 coherent trees,
106 runs, 412 rows (273 with bounds of non-zero width),
33 refused, 44 transfer-variant runs, 150 partition-bound checks, 44
followed rows; 60/60. **Negative
controls** (full harness): G formed from S alone instead of F ∧ S — 22
cases fail; success branches ignored (G empty) — 27; S's lost terms left
out of G's — 26; the cover of F's lost terms left out of G's — 4; the
per-row house overrides ignored — 1 (the transfer variant: overrides
are rare in generated models), and the hand-computed override fixture of
`test_truncation.py` catches it directly. For FR-42 (engine mutated):
the partition sums taken over the expansion rows too — 21 cases fail;
a followed row's expansion upper bound summed from the lower bounds —
15; an `OK` row listing its cut sets again (D-20 reverted) — 27, and
`test_truncation.py`'s hand fixture.

**Listing limit (FR-5, V&V D-26).** Each case's fault tree, when it has
at least three minimal cut sets, is listed with `--mcs-limit` at a third
of their number, and so are its prime implicants (weighted p for an event,
1 − p for a negated one); each coherent event tree's rows are listed with
a limit of 2, exactly and truncated at cut-off 0. Every capped listing
must hold the most probable against the oracle's cut sets, ties aside:
each listed one at least as probable as the N-th, each strictly more
probable one listed. Evidence (CI seed): 19 fault trees, 28 prime-
implicant listings and 82 event-tree rows with a cap below their count;
60/60. Engine unit tests compare both best-first searches with brute
force (every product enumerated and sorted: 200 random families, 600
random coherent functions). **Negative control**: the previous listing
(a depth-first walk stopped at the cap) restored — 26 cases fail, and
both unit tests.

**Cofactor stage (FR-50).** Every case's fault tree and event tree is
quantified with importance cofactors by the one-sweep method (the
default) and by two passes per variable (`--cofactors per-variable`) and
compared as in the order stage: Birnbaum importance and the conditional
frequencies F(x = 1), F(x = 0) within rounding, everything else
identical. Evidence (CI seed): 120 trees; 60/60. **Negative controls**
(engine mutated; the stage and the unit test): each edge's skipped range
including its own level — 58 cases fail, and the unit test; the low
edge's reach weighted by p instead of 1 − p — 55 cases, and the unit
test; the plan ordered by node numbers (D-25, found this way) — 4 cases
of the GC stage, and the unit test's structural-order check. On the
Aralia trees with the largest share of importance: edfpa14q with
Birnbaum 0.30 s against 2.06 s (0.22 s without Birnbaum), edf9204 1.98 s
against 3.87 s; the 32-row benchmark tree with importance 9.2 s against
24.5 s; Birnbaum within 3e-14 of P(top), cofactors within 3e-14
relative, of the per-variable passes.

**Multi-tree stage (FR-44).** When the transfer variant's target tree has
its own initiator (half the cases), both trees are quantified in one
process (`ET-TEST,ET-TEST2`), by default and with collection forced at
every safe point, and each tree's results compared with its own process
as in the order stage (`results_differ`); `quantify.py --one-process` is
compared with the default tree by tree. Evidence (CI seed): 64 runs,
128 tree results (92 byte-identical, the others equal to rounding: a
later tree may get a different variable numbering), 32 `quantify.py`
comparisons; 60/60. **Negative controls** (engine or `quantify.py`
mutated; `test_multi_tree.py`, `test_house_cache.py`, and the full harness
for the first): house values set only for rows with overrides (so a row
inherits the previous row's, across trees too) — 12 and 4 hand checks,
11 harness cases; in one process, truncated trees all quantified as the
first — 2 checks; later trees quantified without their Monte Carlo
options — 3 checks; `quantify.py --one-process` dropping the engine flags
— 3 checks. On six event trees each using Aralia edf9204 whole, one
process takes 18.7 s against 28 s for six, byte-identical output.

**House-override stage (FR-43).** Each case's event tree is given random
per-sequence house overrides (on each row with probability 0.6, a random
non-empty subset of the model's house events with random values, from a
random stream of its own, so every other stage sees the same cases as
before) and quantified with collection forced at every safe point.
Against the oracle, under each row's own house values: every row's
frequency, and for a coherent row that is not OK its cut sets. The
shared compiler, which keeps the gates a change does not reach, is then
compared with a fresh compiler per row as in the order stage. Evidence
(CI seed): 16 event trees (the 44 cases without house events have
nothing to override), 73 rows, 53 of them with overrides; on house
changes 37 cached gates dropped and 31 kept; 60/60. The same trees are
quantified truncated (FR-49), when their functional events are coherent,
at cut-offs 0 (every row exact) and 1e-3 (every row bracketed): 50 rows
against the oracle; a non-coherent tree must be refused. On the
edf9204 benchmark tree (8 rows alternating two house configurations,
the large functional event reaching no house event), truncated at
1e-10: 77 s against 139 s with a memo per configuration (the large top
built once instead of twice), byte-identical output. Negative control for FR-49: the memo keyed by the
gate alone (house values ignored) — 4 cases fail, 2 hand checks.
**Negative controls**
(engine mutated; the full harness, `test_house_cache.py` and
`test_transfers.py`): dependencies not followed through referenced gates
— 6 cases fail, 5 hand checks; nothing ever dropped — 11 cases, 5 hand
checks, and `test_transfers.py`; the changed set taken from the new
overrides only (an override removed goes unnoticed) — 9 cases, 5 hand
checks. Control: clearing the whole cache on any change (the previous
behaviour) passes all 60 cases and fails only the hand test's gate
counts. On a benchmark tree — Aralia edf9204 whole as one functional
event and two small functional events on house events, 8 rows flipping
their overrides — 4.7 s and 0.67 GB against 11.6 s and 1.35 GB for the
previous engine, byte-identical output.

**Shared-compiler stage (FR-38).** Every case's event tree, and the
transfer variant's, is quantified with one compiler for all rows (the
default) and with a fresh compiler per row (`--compile per-row`) and
compared exactly as in the order stage. Evidence (CI seed): 120
event trees, 2 of them with byte-different output (the harness's
small trees mostly discover variables in the same order row to row, so
the stage rarely compares different BDDs — its strength is exercising
the shared paths: cache reuse across rows, cache drops on per-sequence
house overrides, transfer hops, and — through the GC and reorder stages,
which now run shared — collection and reordering across rows); 60/60.
**Negative controls** (full harness, 60 CI-seed cases): row coherence
taken from the shared compiler's global flag — 2 cases fail; the gate
cache kept across a change of house overrides — 8; XOR not counted as
non-coherent in the per-row check — 10. On a 32-row tree over five large
subtrees of Aralia edfpa14q the two modes give byte-identical output,
209 s and 232 s.

**Reorder stage (FR-35).** Every case's fault tree and event tree, and
the transfer variant's event tree, are quantified with dynamic reordering
forced at every safe point (collection at every safe point, sifting
whenever anything is live), once from the default order and once from
reverse DFS, cut sets and prime implicants included, and compared with
the default exactly as in the order stage; and three runs of each
non-default variant (reverse DFS, forced reordering, both) must be
byte-identical. Evidence (CI seed): 1402 compilations with reordering
forced, 1242 of them sifted at least once, 591 where the last sifting
shrank the BDD (so the order genuinely changed); 60/60, and the same
counts on a second run. (603 before FR-43: in the transfer variants,
gates now kept across a house change alter what is live at a safe point;
the previous behaviour, restored as a control, gives 603 again.)
**Negative controls** (engines mutated one at a time, the stage alone on
the 60 CI-seed cases, and the unit tests): the two new children of a
swapped node exchanged — 53 cases, 4 unit tests; the basic events not
renumbered after sifting — 48 cases, no unit test (the renumbering is in
the compiler); the interaction matrix ignored (every swap a relabelling)
— 42 cases, 3 unit tests; pinned handles not remapped — 32 cases, no
unit test; the rebuild using the old variable index — 54 cases, 1 unit
test; a freed node left in its unique table — 55 cases, 4 unit tests.
Unmutated: 0.

**Truncation stage (FR-34).** Every case's fault tree is quantified with
`--truncated` at cut-off 0, at a cut-off strictly between each pair of
adjacent distinct minimal-cut-set probabilities (their geometric mean,
where they differ by more than 1e-6 relative, so no product sits within
rounding of the cut-off — the exact tie is a unit test), and above the
largest, each with no order limit and with limits 1 and 2. Against the
oracle's minimal cut sets (enumerated, not the engine's): the retained
set is exactly {m : P(m) ≥ cut-off, |m| ≤ K}, each with its probability;
the lower bound equals the oracle's probability of their union
(enumerated over the truth table); the rare-event sum is Σ P(retained);
upper at most min(1, lower + error bound) (FR-46: exactly that with
`--upper-budget 0`, everything else identical) with a non-negative bound;
the oracle's exact P(top) lies within [lower, upper]; and, sharper, the error
bound is at least the probability of the union of *all* lost minimal cut
sets (each contains a counted term: it cannot contain a retained one);
cut-off 0 without a limit is exact with a zero bound. Non-coherent
trees must be refused. Evidence (CI seed): 30 coherent trees, 390
truncated runs (325 with a non-zero error bound, 320 with lower < exact
P(top), i.e. bounds that matter), 30 non-coherent trees refused; the
FR-46 upper bound tighter than the sum bound in 314 runs (all by the full
union: the harness's trees fit the budget), exact in 65, the sum bound in
11 where the union gains nothing; 60/60. **Negative controls** for FR-46
(engine mutated; full harness and `test_truncation.py`): the union built
without the lost terms — 35 cases fail, 12 hand checks; the hybrid bound
without the sum of the remaining lost terms — 28 cases, 5 hand checks;
the split walk stopping after its first split (a looser but still valid
bound) — not caught by the harness, which checks that bounds hold, not
how tight they are; 5 hand checks catch it (the budget sweep and the
exact-union expectations). **Relative cut-off (FR-47).** For R = 0.5,
0.05 and 1e-3, `--truncated-relative R` against the oracle: the retained
set is exactly the cut sets at or above the cut-off used; that cut-off
is min(R × reference, estimation cut-off) and at most R × P(top), so
every cut set with P ≥ R × P(top) is retained; the reference is the
oracle's probability of the union of the cut sets at or above the
estimation cut-off, which is R/100^k; the exact P(top) lies within the
bounds. Evidence (CI seed): 90 runs, 39 of them dropping cut sets;
60/60. **Negative controls** (engine mutated; harness and
`test_truncation.py`): the cut-off computed from the estimation cut-off
instead of the reference — 28 cases, 2 hand checks; the ratio forgotten
(cut-off = the reference) — 28 cases, 2 hand checks; the upper bound
taken as the reference — 22 cases, 1 hand check. On the Aralia suite
(local): SCRAM's P(top) within the bounds for 39 of 39 coherent trees at
R = 1e-6 (18 s for the suite) and at R = 1e-9 (42 s).
**Negative controls** (engines mutated one at a time, the stage run
alone on the 60 CI-seed cases): losses of the truncated product not
recorded fail 14 cases; an OR gate not minimized, 8; the order limit
off by one inside the product, 12; a block kept whole when its *most*
probable pair clears the cut-off, 13 (and a unit test); the lower bound
taken as the rare-event sum, 22; lost terms filtered against
themselves instead of the retained cut sets (a zero bound), 26.
Unmutated: 0. One mutant is **not** caught by this stage: a dropped
block's covering term omitted inside the truncated product passes all 60
cases. On trees this small, whole blocks are rarely dropped (the
mutant's bound differs from the correct one in 3 of 390 runs, all on one
case), and there the remaining terms still cover every lost cut set, so
no valid check on the output can object. It is caught by the unit test
`truncated_product_keeps_the_same_set_and_bounds_the_loss`, which checks
the covering property of the truncated product directly.

**Consequence-importance checks (FR-24).** On every case's event tree the
oracle makes one truth-table pass, assigns each state to the one sequence
whose path it satisfies, and accumulates, per end state, F and — with the
event's own factor removed from the state weight — F(x=1) and F(x=0) for
every basic event in the tree's support. It shares no code with the
engine's cofactor pass. Checked per end state: F; F(x=1) and F(x=0) of
every event the engine lists (1e-9 relative); Birnbaum, Fussell–Vesely,
RAW and RRW recomputed from the oracle's frequencies; the event
probability; no listed event outside the support; every support event the
engine omits (its BDDs do not depend on it) irrelevant in the oracle too
(F(x=1) = F(x=0) = F); and the CDF metric's rows identical, bit for bit,
to the CD end state's.

Evidence: 180/180 cases across seeds 20260708, 424242 and 7. For the CI
seed: 630 engine rows checked, 607 with F(x=1) ≠ F(x=0), 144 omitted-event
checks, 27 infinite-RRW cases, 294 rows with negative FV (failures that
move frequency out of an end state, mostly out of OK), in 33
non-coherent and 27 coherent event trees. **Negative controls:** an engine
mutated to compute cofactors from the failure-only logic, rescaled to the
exact sequence frequency (success branches treated as constant, the
cut-set habit), fails 57 of 60 cases, 44 of them on the CD group itself;
an engine mutated so that a sequence not depending on x contributes zero
instead of its frequency fails 28 of 60.

### 5.3 Partition property

Σ P(sequence) = 1 is asserted per generated event tree in §5.2 (against
the oracle, and the engine's own reported sum) and was confirmed on the
demo model in §5.1. This is a structural check no single-sequence
comparison provides: the sequence table covers the outcome space exactly
once. On the committed model it is enforced twice on every CI run:
structurally by the partition lint (§4.1) and numerically by
`ci/quantify.py`, which fails when the engine's reported sum deviates
from 1 by more than 1e-9 on a tree without per-sequence house-event
overrides (those change the logic per sequence, so the sum need not be 1;
they are reported instead).

### 5.4 Cross-verification against SCRAM (generated models)

`ci/crosscheck_scram.py` exports models to MEF (`--expand-ccf`) and
compares every sequence probability against SCRAM — an independently
authored BDD engine — at tolerance 2e-5 (bounded by SCRAM's
6-significant-digit report). Evidence at v0.1.0: the demo model plus 75
generated models across two seeds, **every sequence agreeing**. Evidence
for v0.2.0 (workflow run 36247632297 on commit `aa035dc`, the engine of
the release): the demo model plus 100 generated models, 444 sequences,
**every sequence agreeing**. Each tree's own rows only: the MEF export
carries no transfers (FR-11, §8). Evidence for v0.3.0 (workflow run
40594409815 on the release branch, `59ae559`, Ubuntu 24.04 — F-11): 169
checks — the demo model, 100 generated models and 68 transfer variants
exported with MEF links (FR-54, FR-55) — 938 sequences, **every sequence
agreeing**; the prime implicants of the 56 non-coherent generated trees
identical (220 products); SCRAM's Monte Carlo means within 5 standard
errors of the exact expectations on all 100 uncertainty variants, none
refused. Validates FR-4/8/9/11/14 against an
implementation with no shared lineage. Since FR-30, every generated case
whose fault tree is non-coherent also has its complete prime-implicant
set compared with SCRAM's (`--prime-implicants`, no order limit, on an
FT-only export). Workflow run 36257686826 (commit `67234bf`): the demo
plus 100 generated models, 444 sequences, every sequence agreeing, and
the complete prime-implicant sets of all **56 generated non-coherent
fault trees identical** in both engines (220 products).

Since FR-54 and FR-55 the cross-check also covers transfers and
uncertainty, in an engine with no shared lineage. Each generated case's
transfer variant (the harness's, when it has no per-sequence house
overrides) is exported with the transfer as a MEF link: SCRAM follows the
link and reports the target's rows under their own names, and every
sequence probability under each initiating event must equal Canopy's.
Each case's uncertainty variant (CCF factor uncertainty dropped: MEF has
none) is exported with its distributions — pre-expanded, so an uncertain
CCF total reaches SCRAM as coefficient × a shared parameter — and SCRAM's
Monte Carlo mean of every sequence probability must lie within 5
standard errors of the exact expectation computed by the harness's
oracle, plus SCRAM's 6-significant-digit report (D-35). Workflow run
36936270689 (branch commit `7989b9f`, engine and tools identical to the
merged commit): the demo plus 100 generated models, 444 sequences
agreeing and 56 prime-implicant sets identical as before; **68 transfer
variants, 494 sequences, every one agreeing with SCRAM** (32 variants
with overrides not exportable); **100 uncertainty variants, 440 sequence
means, every one within tolerance of the exact expectation** (none
refused by SCRAM's sample-domain check at these distributions). SCRAM
thus confirms independently the link semantics (the target's paths
conjoined with the row's) and the meaning of every exported distribution
— mean, shape and the sharing of a parameter's sample across its uses.

Convention finding (not a defect): SCRAM's alpha-factor implements the
non-staggered NUREG/CR-5485 formula; this engine defaults to staggered.
Switching the demo group to `testing: non-staggered` reproduces SCRAM's
raw-mode result to all displayed digits — both implementations are
internally correct; the convention difference is documented in
`docs/quantification.md` because it is exactly the kind of silent
between-tool discrepancy that corrupts real PSA transfers.

### 5.5 Aralia industrial benchmark suite

`ci/benchmark_mef.py` ran all 43 Aralia fault trees (the community's
standard BDD benchmark set, bundled with SCRAM; 25–1567 basic events,
coherent and non-coherent, 1036 NOT gates across the suite) through both
engines under a common timeout and memory cap:

* **41 of 43 agree on exact P(top)** to SCRAM's reported precision,
  spanning probabilities from 7.8e-1 down to **1.058e-13** (das9209) —
  the regime where approximate methods and naive floating point fail —
  and including cea9601 at 4.3 million BDD nodes.
* **das9701** (2226 gates): this engine exceeds 3 GiB where SCRAM
  succeeds. This is the predicted consequence of static DFS variable
  ordering without sifting (documented in `docs/limitations.md` *before*
  the benchmark was run) — a limitation that fails where and how it was
  documented to fail.
* **nus9601** (1567 events): both engines exceed available memory in the
  test environment; no comparison obtained.

Zero disagreements. Validates FR-4/8/15 at industrial scale.

Prime implicants against SCRAM on Aralia (`--primes 3`, workflow run
36255322868): das9601 identical (no prime of order ≤ 3 in either
engine); cea9601 not compared — SCRAM did not finish within 900 s where
Canopy lists its 924 primes of order ≤ 3 in about 12 s; das9701 beyond
both engines within the limits. The independent prime-implicant leg is
therefore the generated-model cross-check of §5.4. Re-run for
v0.2.0 in the same workflow run (4 GiB cap per side, 120 s timeout):
identical outcome — 41 agree, 0 disagree, das9701 and nus9601 incomplete
for the reasons above. Re-run for v0.3.0 in workflow run 40594409815
(same limits): **42 agree, 0 disagree, 1 incomplete** — das9701 now
within the cap since garbage collection (below), nus9601 beyond both
engines. The run's importance and prime-implicant summaries were not
retained (the annotation step kept only ten lines; fixed for later runs).

After garbage collection (FR-27), locally on macOS/arm64: das9701
quantifies with a 2.05 GB peak resident set (5.18 GB before, above the
4 GiB cap) in 21 s, P(top) = 7.446943e-2, agreeing with SCRAM's
7.44694e-2 from the run above; full Birnbaum importance on it takes 32 s
(D-14). CI re-run under the 4 GiB cap (workflow run 36250205253 on
commit `79409e8`): **42 agree, 0 disagree, 1 incomplete** — das9701
now agrees with SCRAM inside the cap (the roadmap's v0.3 criterion
"42/43"); nus9601 still exceeds memory in both engines.

**On every push (since the commit adding `ci/aralia_regression.py`).**
SCRAM's P(top) for the 42 trees it quantifies is committed as reference
data (`ci/fixtures/aralia-scram-reference.json`, with its provenance:
SCRAM commit b85b789, command, workflow run) — external reference values,
like the SciPy values of §4.2, not Canopy results. The CI job `aralia`
fetches the Aralia inputs at the same pinned SCRAM commit, quantifies
every tree with Canopy under the 4 GiB cap and a 120 s timeout, and fails
unless all 42 agree within 2e-5; wall time, BDD arena size and peak
resident memory are reported in the job summary (not gated). Local run
(macOS/arm64): 42 of 42 agree, 31 s in total. First CI run (commit
`daccb56`, Linux/x86-64): 42 of 42 agree; das9701 44.9 s with a 1.58 GB
peak resident set under the 4 GiB cap. A reference value
perturbed by 1e-4 relative is reported as a disagreement and fails the
run. The job runs twice, with the default and the reverse-DFS variable
order (FR-33): 42 of 42 agree in both (local run). This turns the
industrial-scale leg, previously on demand, into a
regression test of every change; the SCRAM build itself (for new
reference values, importance and prime implicants) stays on demand.

**Dynamic reordering against SCRAM (FR-35).** `aralia_regression.py
--reorder` quantifies every tree with `--reorder` and gates on the same
agreement: local run **42 of 42 agree** (also 42 of 42 from the
reverse-DFS order). Sifting ran on 18 trees and never ended with a larger
arena (geometric mean 0.47× the default over all 42; edf9202 9,145 nodes
instead of 1.70 million, elf9601 30 thousand instead of 2.02 million,
cea9601 190 thousand instead of 4.33 million); peak memory fell on 16
trees. It is slower — about seven times over the suite (175 s against
26 s) — and on das9701 it
stalls at 4.6 million nodes with a higher peak than without it, where
the static reverse-DFS order reaches 0.76 million. CI runs this setting
on every push (job `aralia`, 600 s timeout). nus9601 is still not
quantified with `--reorder` after one hour, from either static order
(6.2 GB and 1.5 GB resident at the limit, against 7.7 GB within 300 s
without reordering); it remains covered only by FR-34's bounds.

**Truncated quantification against SCRAM (FR-34).**
`aralia_regression.py --truncated CUTOFF` quantifies every tree by
truncated minimal cut sets and gates on SCRAM's exact P(top) lying within
Canopy's bounds (within the 2e-5 reference tolerance); non-coherent trees
must be refused, and a coherent tree refused, or a non-coherent one
quantified, fails the run. Local run at cut-off 1e-12 (macOS/arm64): **39
of 39 coherent reference trees within the bounds**, relative width
(upper − lower)/upper ≤ 1e-3 on 36 of them (median 3e-8); the three
exceptions have P(top) near or below the cut-off (das9204 2.2e-11,
das9209 1.1e-13, edf9206 8.6e-12), where the interval is correct but
wide. cea9601, das9601 and das9701 are refused as non-coherent. Most
expensive: edf9204, 4.6 million retained cut sets, about 115 s and 8 GB
(exact: 1.9 s). At cut-off 1e-10 the same 39 of 39 hold (median width
4e-6, ≤ 1e-3 on 34) in 65–76 s for the suite (two local runs, nus9601
excluded) with a 1.4 GB peak;
CI runs this setting on every push (job `aralia`, 4 GiB cap). With FR-46's
tightened upper bound (default budget, local run): 39 of 39 still within
the bounds, 22 intervals narrower (median width 3.8e-6 → 2.8e-6; edf9202
9.2e-8 → 1.0e-8, jbd9601 2.5e-9 → 2.6e-10), the suite in 70.5 s against
76 s before (no measurable slowdown); on the trees where the budget is
used, measured back to back against `--upper-budget 0`, 0.3–0.5 GB more
peak memory (edfpa14b, elf9601, edf9206, edfpa15b, edfpa14p); a 4-million
node budget narrows further (edfpa15b 2.2e-6 → 4.5e-7) at up to 1.5 GB
more. nus9601, which neither engine quantifies
exactly, is bounded instead: at cut-off 1e-8, 12 retained cut sets and
9.939274e-6 ≤ P(top) ≤ 2.716193e-2 — certified but wide, the union bound
summing a very large number of dropped products (FR-46 does not narrow
it: even the union of the most probable decade of lost terms exceeds a
16-million-node budget; 28 s at the default budget, 54 s at 16 million); at 1e-10 it does not
finish within 400 s. A reference value moved 1e-3 relative outside the
bounds fails the run. Before the covering-term accounting, a numeric
version (each dropped block counted as the smaller of its two sides'
total probability, absorption ignored) gave widths hundreds of times
larger on several trees (edfpa14b: 9.1e-4 against 1.4e-6); the full-product version (products formed, minimized,
then truncated) gave similar widths but reached 8.5 GB on nus9601 at
1e-8.

**Importance against SCRAM (FR-6).** `benchmark_mef.py --importance`
compares, per basic event SCRAM reports, our Birnbaum importance with
SCRAM's Marginal Importance Factor (same definition) and our RAW with
SCRAM's, at the P(top) tolerance. SCRAM reports importance only for
events occurring in its products, so this pass limits products to order
2 (F-5). Workflow run 36250941513 (commit `e2c7029`): **34 trees agree on
3,730 events** (max relative difference 4.8e-6), 7 trees not compared
(SCRAM reported no event), and one tree, das9601 (non-coherent: 14 NOT
gates), where SCRAM's MIF has the opposite sign to ours for 32 events and
its RAW is negative — impossible for a ratio of probabilities. Adjudicated
by definition: re-quantifying das9601 with e10 at probability 1 and 0
gives P(top) = 3.734087e-2 and 3.899994e-3, a difference of +3.344088e-2 —
our Birnbaum exactly, SCRAM's with the sign flipped (F-6). The runner now
performs this adjudication itself with SCRAM alone (SCRAM's own
requantification against SCRAM's importance), so a reference
inconsistency is reported as such and only a disagreement the reference
does not resolve fails the run. First automated run (workflow run
36252065582, commit `021ebd5`): **34 trees agree on 3,763 events**, 0
disagree, 7 not compared, and for all 32 events SCRAM reports on
das9601, SCRAM's own requantification confirms our value against its
reported MIF (e.g. e10: SCRAM's P(S|e) − P(S|¬e) = 3.344091e-2, ours
3.344088e-2, its MIF −3.344090e-2).

### 5.6 Exchange-format round trip

Export (`--expand-ccf`) → import → quantify reproduces direct
quantification of all three demo fault trees to 12 digits. Validates
FR-14/15 jointly: neither direction loses semantics.

Since event trees and CCF groups import (FR-15), the round trip runs on
every property-harness case (§5.2): export with CCF groups pre-expanded,
import, validate, requantify the event tree — every sequence probability
must equal the original to 1e-12 — and, for non-staggered groups (the MEF
convention), again with the groups exported raw and re-expanded by the
engine. Evidence at the CI seed: 60/60 cases, 60 expanded and 15 raw-CCF
round trips. **Negative control:** an importer that swaps each fork's
failure and success paths fails all 60 cases. `ci/test_import_mef.py`
checks the importer on hand-written MEF files: untyped references, both
CCF encodings against a hand-computed non-staggered P(top), an event tree
with a shared end state, a collected basic event and a given initiator
frequency against hand-computed frequencies, and each refusal rule.

### 5.7 Special functions against SciPy (on demand)

`ci/crosscheck_special_functions.py` runs
`engine/examples/special_functions_grid.rs` and compares every value with
SciPy 1.17.1 (`ndtri`, `gammaincinv`, `gammainccinv`, `betaincinv`,
`gammaln`: Cephes and Boost, no shared lineage with the engine). Grid:
Φ⁻¹ at 2,314 points from 1e-300 to 1 − 1e-15; gamma quantiles for 10
shapes 0.02–5,000 and beta quantiles for 10 shape pairs (incl. Beta(200, 1),
Beta(0.5, 1e4) and the D-6 family), 317 u values each down to 1e-200;
ln Γ at 14 points. Worst relative errors: Φ⁻¹ 7.7e-16, ln Γ 1.8e-15,
gamma 1.3e-13, beta 1.9e-11 (tolerances 1e-14, 1e-13, 1e-11, 1e-10).
Values near 1 are compared on 1 − x after discounting 4 ulps of 1.0,
the precision x itself can carry there. This leg found D-5 and D-7.
Validates FR-20's sampling transforms.

---

### 5.8 Cross-toolchain reproducibility (every push)

NFR-1 promises bit-for-bit reproducibility from a tag; in practice the
toolchain a reader has will differ from the one that produced the
evidence. The CI job `toolchains` builds the engine with the minimum
supported Rust (1.75.0) and with the latest stable, runs the engine unit
tests on 1.75, checks that neither build rewrites `engine/Cargo.lock`,
and requires the two binaries' outputs to be byte-identical: the demo
model quantified by `ci/quantify.py` with 10,000 Monte Carlo samples,
and each demo fault tree with 2,000 kept draws. Evidence for v0.2.0:
identical outputs between Rust 1.75.0 and 1.93.1 on macOS/arm64 (local,
before the job existed); the job enforces the same on Linux/x86-64 on
every push from the v0.2.0 release commit on. The comparison covers the engine
build only; Python tooling results are checked on 3.9 and 3.12 by the
suites that ran on each (§4.2).

### 5.9 SCRAM test-suite regression (every push)

SCRAM bundles some 340 MEF inputs with its source, and its own tests
publish expected results for some of them. `ci/scram_suite_regression.py`
(CI job `aralia`, FR-51) runs Canopy's importer and engine against those
published values and the importer against every input. The inputs are
fetched from SCRAM's repository at the pinned commit and never committed
(SCRAM is GPL-3); `ci/fixtures/scram-suite-reference.json` records only
the expected values, each with the test file and line it comes from.
SCRAM's `EXPECT_DOUBLE_EQ`/`EXPECT_EQ` are checked to 1e-12 relative
(Canopy's arithmetic order differs), `EXPECT_NEAR` to SCRAM's absolute
tolerance, Catch2's `Approx` to its default 100 float epsilons. Evidence
at SCRAM b85b789:

* **Fault trees:** P(top) of 22 inputs against the exact
  (non-rare-event) branch of SCRAM's tests: the Boolean-logic cores (and,
  or, at-least, NOT, XOR, NAND, NOR, constant-true and constant-false
  functions), an alpha-factor and a beta-factor CCF group (0.05298 and
  0.04308 to 1e-5, so the MEF CCF conventions of FR-15 agree with
  SCRAM's own expectations, not only with SCRAM's output), TwoTrain,
  Theatre, ne574 (1e-6), the 200-event autogenerated tree (1e-5) and
  Lift. 22/22 agree. Lift's published tolerance (1e-5 absolute on
  1.2e-5) carries no information; it is kept for completeness.
* **Event trees:** 13 published end-state probabilities — bcd.xml
  (split fractions and a named branch reused twice), attack.xml
  (fractions given as parameter arithmetic), the gas-leak reactive tree
  (private fault trees referenced by full path, basic events valued by
  a parameter expression; 8 sequences at 1e-5) and TwoTrain's unity tree
  (two files) — all agree, every tree's sequences summing to 1. Because
  SCRAM's tolerances are loose, the same trees are checked against
  hand-derived closed forms to 1e-12, and so is the linked pair
  gas_leak.xml + gas_leak_reactive.xml (an event-tree link followed as a
  transfer, no published value): 30 end states agree.
* **Uncertainty (FR-52):** the two bundled trees whose distributions
  SCRAM's tests publish results for, SmallTree and BSCU (lognormal
  failure rates of `<exponential>` events over SCRAM's default mission
  time of 8760 h, rates shared by several events), give P(top) at the
  point values (0.0267768 vs 0.02678 ± 1e-5; 0.1124087 vs 0.1124087 ±
  1e-4), the mean of P(top) (0.025078 vs 0.0253 ± 1e-3; 0.11505 vs
  0.117 ± 5e-3) and its standard deviation (0.021399 vs 0.022 ± 2e-3;
  0.18102 vs 0.183 ± 5e-3) — Canopy at 1,000,000 samples, so the
  differences are SCRAM's own 10,000-trial noise (about one of its
  standard errors) — and the published minimal cut sets (2 and 10, by
  MEF name): 8/8 agree. Two importer mutants make this check fail on
  its own: the MEF lognormal mean read as the median (P(top) and the
  means off), and a distribution parameter sampled per use instead of
  once per trial (BSCU's standard deviation off) — so SCRAM's numbers
  confirm both conventions, not only Canopy's own tests.
* **Sweep:** all 295 bundled inputs outside `input/Aralia` (that suite
  is §5.5's) are imported one by one with SCRAM's default mission time:
  54 import, then validate without error and quantify (event trees:
  partition = 1); 241 are refused, each
  with an `ERROR:` message and no traceback; the imported set equals the
  fixture's, so coverage changes in either direction are deliberate. Of
  the 141 inputs SCRAM's initializer tests require to be rejected, 140
  are refused; the deviation, `custom_xmlns.xml`, fails SCRAM's schema
  because of an attribute in a foreign XML namespace on an AND gate,
  which Canopy imports as the AND it is. The refusals are honest scope
  limits (basic events without a probability, normal, Weibull, GLM and
  other unsupported expressions, substitutions, alignments, extern functions,
  rules and other event-tree instructions, single-path forks, MGL and
  phi-factor groups, components) or invalid inputs. Before FR-51 the
  sweep crashed the importer on two kinds of input (D-27), and during
  FR-52's development it hung on one (D-31); every subprocess of the
  regression now has a timeout, so a hang is reported as a failure.

`ci/test_import_mef.py` adds hand-computed fixtures of its own (not
derived from SCRAM's files): split fractions with a named branch used at
two places, the failure path listed first, an expression-valued
initiator frequency and no fault tree at all; two files with private
fault trees, a public event shadowed by a private one, a house event
without `<constant>` and an event-tree link over a shared support gate
(frequencies that a product of marginals would get wrong); a
functional-event name repeated across trees (D-28) and collecting
different events by branch; for FR-52, distributions shared through a
parameter, an inline gamma, a beta parameter, `<exponential>` events
over a given mission time and a multiple of it, both lognormal forms and
a level conversion, all against hand-computed values; and 39 refusal
cases (90 checks). **Negative controls:**
12 importer mutants (failure path by order instead of state, the
success fraction as the failure probability, the tree scope skipped or
consulted after public names, `sub` as `add`, one functional event per
name, the D-28 gate key, links dropped, house default true, link rows
given metrics, attributes not trimmed, CCF factor range unchecked): all
12 caught by `test_import_mef.py`, 7 of them also by the SCRAM suite;
for FR-52, 7 more (lognormal mean read as the median, level conversion
inverted, gamma mean k/θ, a silent 8760 h mission time, a distribution
parameter inlined per use, rate units unchecked, lognormal (μ, σ) mean
taken as e^μ): all caught by `test_import_mef.py`, 2 also by the SCRAM
suite.
Imported through the new importer, the Aralia suite agrees 42/42 as
before (§5.5).

### 5.10 MEF export of distributions (every PR)

`ci/test_export_mef.py` (FR-53) exports a hand-built model with every
kind of distribution — a shared lognormal rate of two rate-mission
events over different mission times, a beta parameter, an inline gamma,
a constant parameter, an event-level uniform, a non-staggered CCF group
with an inline lognormal total — and checks the XML element by element,
then imports it back: parameters (same IDs, units, values and
distributions), failure models and the CCF group identical, the
event-level distribution returned on the probability itself, P(top)
equal to 1e-12, and — on a variant without the event-level distribution,
whose every sampling key then survives — the Monte Carlo mean and
standard deviation equal to rounding. The pre-expanded export writes
each expanded event as coefficient × a parameter holding the total
(non-staggered coefficients 0.95/1.05 and 0.1/1.05 checked), which
Canopy's importer refuses as documented; every refusal is exercised;
a three-member beta group is exported at level 3 and round-trips
(D-32); a per-sequence house-event override is refused (D-33); and
(FR-54) a transfer to a tree of the model is exported as a MEF link — a
transfer-only target without an initiating event — and imports back with
every row equal to 1e-12, the followed ones included, over a support gate
shared by both trees (one followed row impossible, which a product of
marginals would miss), while a transfer to a tree outside the model stays
an ordinary sequence with a note. 38 checks.

The property harness re-exports each case's uncertainty variant (§5.2)
with its distributions and imports it back: every basic event's
distribution must come back identical (a parameter as the same
parameter, an inline or event-level one on the probability, the CCF
total in raw mode), the point sequence probabilities equal to 1e-12, and
the imported model's Monte Carlo mean of every sequence probability
within the harness's tolerance of the exact expectation. A case whose
group has CCF factor uncertainty (no MEF form) is exported without it
and compared with the oracle of the same variant without it; a staggered
group with an uncertain total is not representable on import and is
counted. Evidence at the CI seed: 48 of 60 cases round-trip (30 without
CCF, 15 with a raw non-staggered group, 3 pre-expanded with a constant
total; 9 of them without their factor uncertainty), 193 rows; 12 not
representable.

The harness also exports each case's transfer variant (§5.2) with the
transfer as a MEF link (FR-54) and imports it back: every row — own rows,
the transfer row and its followed expansions — must equal the oracle.
Variants with per-sequence house overrides are not exported (D-33) and
counted. Evidence at the CI seed: 48 variants, 310 rows (119 followed);
12 with overrides. This stage found D-34: the importer refused the
fork-less target tree that the generator produces when a tree's only
row bypasses every function.

**Negative controls:** 7 exporter mutants (the lognormal error factor written at
another level, beta arguments swapped, distribution parameters inlined
at each use, the beta factor at level 2 — D-32 —, the CCF total
without its distribution, staggered coefficients for every group, the
event-level distribution dropped): all 7 caught by
; 6 also by the harness (20 cases), the D-32 one
only by the test, the harness generating alpha-factor groups only.
For FR-54: transfers exported as plain sequences (caught by
`test_export_mef.py` and by 15 of 20 harness cases) and the fork-less
refusal restored (caught by `test_import_mef.py` and 2 of 20 harness
cases).

### 5.11 Synthetic full-scope benchmark (on demand)

The roadmap's v0.3 exit asks that truncated quantification complete on
full-scope models (at least 10,000 basic events and 20,000 gates) and,
wherever the exact BDD also completes, bracket its result (FR-57).
`ci/generate_fault_tree.py` writes coherent fault trees as MEF from a
seed; `ci/benchmark_synthetic.py` imports each through the MEF importer
(FR-51) and quantifies it exactly (`--prob-only`, 300 s) and truncated
(cut-off 1e-8, 900 s), under a 6 GiB address-space cap, gating on the
two conditions. Figures are indicative (one Linux machine, 2 cores,
8 GB; F-8).

The `psa` structure is the shape of a linked fault-tree PSA: components
of one or two failure modes (1e-4–1e-2, log-uniform), trains of 3–8
components, front-line systems failing on all of 2–4 trains (or 2 of 3)
or on their common-cause event (1e-6–1e-4), support systems whose trains
are shared by the trains of the systems they serve, and sequences — an
initiator (1e-3–1e-1) and one system, two, or one OR two others —
under an OR top. About 40,000 basic events give about 21,000 gates.
Three sizes, three seeds each:

| model | basic events | gates | exact P(top) | truncated bounds | rel. width | verdict; how | time (s) | peak RSS (MiB) |
|---|---|---|---|---|---|---|---|---|
| psa 1000 s1 | 953 | 513 | 3.387608e-04 (4.6 s, 470 MiB) | [3.3004e-04, 3.5692e-04], 941 retained | 7.5e-02 | WITHIN; exact, upper sum | 2.5 | 390 |
| psa 1000 s2 | 921 | 480 | 1.286384e-04 (3.0 s, 509 MiB) | [1.2263e-04, 1.4252e-04], 204 retained | 1.4e-01 | WITHIN; exact, upper sum | 2.1 | 371 |
| psa 1000 s3 | 1033 | 546 | 1.387653e-03 (14.8 s, 916 MiB) | [1.3708e-03, 1.4185e-03], 3251 retained | 3.4e-02 | WITHIN; bonferroni, upper sum | 29.7 | 1118 |
| psa 5000 s1 | 4871 | 2617 | crash/oom (56.4 s) | [3.5088e-03, 3.7644e-03], 8297 retained | 6.8e-02 | bounds only; bonferroni, upper sum | 31.8 | 1277 |
| psa 5000 s2 | 4900 | 2586 | crash/oom (44.6 s) | [9.4765e-04, 1.1237e-03], 5303 retained | 1.6e-01 | bounds only; bonferroni, upper sum | 21.9 | 1071 |
| psa 5000 s3 | 4951 | 2647 | crash/oom (76.9 s) | [8.3260e-03, 8.5470e-03], 7311 retained | 2.6e-02 | bounds only; bonferroni, upper sum | 25.1 | 1088 |
| psa 40000 s1 | 39448 | 20959 | crash/oom (71.2 s) | [2.4661e-02, 2.6280e-02], 46144 retained | 6.2e-02 | bounds only; bonferroni, error unfiltered, upper sum | 43.9 | 2248 |
| psa 40000 s2 | 40161 | 21261 | crash/oom (95.4 s) | [1.8698e-02, 2.0413e-02], 44464 retained | 8.4e-02 | bounds only; bonferroni, error unfiltered, upper sum | 49.8 | 2647 |
| psa 40000 s3 | 39751 | 21097 | crash/oom (82.1 s) | [2.1160e-02, 2.2964e-02], 47973 retained | 7.9e-02 | bounds only; bonferroni, error unfiltered, upper sum | 47.0 | 2690 |

Every truncated run completed — at full scope in 44–50 s and under
2.7 GB — where the exact BDD ran out of memory on every model of 5,000
events or more; where the exact BDD completed, its value lies within the
bounds (3 of 3), the lower bound 1.2–4.7% below it. The lower bounds are
the exact union at 1,000 events (seeds 1, 2) and the Bonferroni bound
from 1,000 events (seed 3) up (FR-56, D-36); at full scope the lost-term
filtering does not fit its work limit (D-37), so the error bound is the
plain sum of the lost terms.

These are the figures since FR-58. At v0.3.0 the same nine runs gave
relative widths of 0.19–0.67 (0.37–0.47 at full scope, in 70–77 s and
under 2 GB): the error bound summed covering terms, each standing for a
block of dropped pairs at the probability of one side, and lost terms
were not multiplied through the AND gates above them. With exact lost
terms the error bound is 14 to 18 times smaller on seed 1 of each size
(1,000 events: 3.78e-4 → 2.69e-5, where the exact value shows 8.7e-6
actually missing from the lower bound; 5,000: 1.76e-3 → 9.9e-5; 40,000: 1.31e-2 → 9.3e-4), and
the Bonferroni bound runs over every retained cut set (46,144 at full
scope, 20,000 before): widths of 0.026–0.16, 0.062–0.084 at full scope,
0.036 there at cut-off 1e-9 (55 s).

**FR-70, the block bound (17 November 2026).** What remained was mostly
the distance between the Bonferroni bound below the retained union and
the min-cut bound above it, about 3% at full scope. Measured first on the
retained sets themselves (seed 1 of each size, cut-off 1e-8, the
`minimal_cut_sets` of the runs above): the lower bound is within 0.05% of
the exact union wherever that union can be computed, so the slack is
entirely in the upper bound, and it is almost exactly Σ P(Cᵢ ∧ Cⱼ) over
the cut-set pairs that share an event — the overlap the min-cut bound
ignores. Blocks recover it. The two models of seed 1, re-run on this
machine with the build before and after FR-70 (so the times compare, even
though the machine is not the one the table above was measured on):

| model | bounds before | width | bounds with blocks | width | blocks | time |
|---|---|---|---|---|---|---|
| psa 5000 s1 | [3.5088e-03, 3.7644e-03] | 7.3e-02 | [3.5088e-03, 3.6852e-03] | 5.0e-02 | 29, all exact | 35 s → 43 s |
| psa 40000 s1 | [2.4661e-02, 2.6280e-02] | 6.6e-02 | [2.4661e-02, 2.5761e-02] | 4.5e-02 | 172, all exact | 49 s → 62 s |

The bracket on the retained union alone goes from 4.5% to 2.2% at 5,000
events and from 2.8% to 0.7% at full scope; the lower bound, the retained
set and the error bound are unchanged, and so is every exact result (the
demo model's quantification is byte-identical). What is left at full
scope is the error bound: 9.3e-4 of a 1.1e-3 total width.

Two other routes were measured on the same retained sets and are **not**
built. The set does split into variable-disjoint components (31 at full
scope), but one holds 95% of the probability, so combining components by
independence changes the bound by less than 0.1%. The Hunter–Worsley
spanning-tree bound (S1 − the weight of a maximum spanning tree of the
pair-intersection graph) is an upper bound too and is tighter than the
min-cut bound at 1,000 and 5,000 events (1.0% against 1.7% above the
exact union at 1,000) but looser at 40,000, and the block bound beats it
at every size.

The `random` structure — a random DAG with the parameters of published
engine benchmarks (F-10) — reported, not gated (`--report-only`):

| model | basic events | gates | exact P(top) | truncated bounds | rel. width | verdict; how | time (s) | peak RSS (MiB) |
|---|---|---|---|---|---|---|---|---|
| random 200 s1 | 200 | 120 | 4.240462e-02 (1.1 s, 155 MiB) | [4.2404e-02, 4.2405e-02], 400 retained | 1.7e-05 | WITHIN; exact, upper hybrid | 1.9 | 168 |
| random 200 s2 | 200 | 120 | 1.405892e-08 (0.1 s, 15 MiB) | [0.0000e+00, 3.3152e-07], 0 retained | 1.0e+00 | WITHIN; exact, upper union | 0.0 | 14 |
| random 200 s3 | 200 | 120 | 2.812333e-01 (0.0 s, 14 MiB) | [2.8123e-01, 2.8123e-01], 177 retained | 2.7e-06 | WITHIN; exact, upper union | 0.5 | 44 |
| random 1000 s1 | 1000 | 603 | crash/oom (55.9 s) | [0.0000e+00, 3.7489e-05], 0 retained | 1.0e+00 | bounds only; exact, upper sum | 1.1 | 115 |
| random 1000 s2 | 1000 | 603 | crash/oom (55.3 s) | [5.5151e-01, 5.5152e-01], 48 retained | 1.8e-05 | bounds only; exact, upper hybrid | 1.3 | 169 |
| random 1000 s3 | 1000 | 603 | timeout (120.2 s) | [0.0000e+00, 9.9170e-06], 0 retained | 1.0e+00 | bounds only; exact, upper sum | 1.4 | 181 |
| random 5000 s1 | 5000 | 3020 | crash/oom (72.3 s) | [0.0000e+00, 1.7322e-04], 0 retained | 1.0e+00 | bounds only; exact, upper sum | 1.2 | 171 |
| random 5000 s2 | 5000 | 3020 | crash/oom (55.7 s) | [1.2749e-03, 1.8462e-03], 2447 retained | 3.1e-01 | bounds only; exact, upper hybrid | 2.7 | 236 |
| random 5000 s3 | 5000 | 3020 | crash/oom (53.7 s) | [0.0000e+00, 5.3920e-03], 0 retained | 1.0e+00 | bounds only; exact, upper hybrid | 5.0 | 265 |

Command: Appendix A.

## 6. Regression strategy

Blocking on every PR and push: static verification (§4.1, including the
`test_validate.py` negative tests), the Aralia regression against SCRAM's
reference values (§5.5), the SCRAM test-suite regression (§5.9), unit
tests (§4.2), the
60-case fixed-seed property harness (§5.2, including the uncertainty
stage and the consequence-importance checks), and the base-vs-head risk-delta report (FR-16, FR-23), which
doubles as an engine regression test: an engine-only change on an
unchanged model must report "quantitatively neutral" and, both sides
being sampled with N = 10,000 and seed 20260708, a paired change band of
exactly zero unless the change touches sampling. On demand (`workflow_dispatch`): SCRAM is built from source
(the one-line boost≥1.73 patch is scripted in the workflow) and both the
generated-model cross-check (§5.4) and the Aralia benchmark (§5.5) are
rerun; §5.7 needs SciPy and is run by hand. Recommended before tagging
any model or engine revision.

---

## 7. Anomaly log

Every anomaly found by the V&V activities, with root cause and
disposition. Findings that were not software defects are logged as F-*.

| ID | Found by | Description | Root cause | Disposition |
|---|---|---|---|---|
| D-1 | Harness design review | Event-tree path would emit minsol-derived cut sets for non-coherent sequence logic (invalid: minsol requires monotonicity) | Compiler's coherence flag computed but not consulted on the ET path | Fixed before exposure; harness asserts refusal (commit "validation: CCF expansion … fix empty-cut-set semantics") |
| D-2 | Property harness (seed 20260708, case 6) | Oracle reported zero cut sets for a tautological top; engine reported the empty cut set | Oracle enumeration started at the first non-empty subset — **oracle** defect; engine was correct | Oracle fixed; empty-set convention documented |
| D-3 | Property harness (seed 424242, cases 14/27/37) | Engine suppressed cut sets when a sequence's failure logic was tautological, leaving a dominant sequence (3.3e-3 /yr in the failing case) with no cut-set explanation, inconsistent with the fault-tree path | Over-broad guard `fail_only != ONE` on the ET path | Fixed: both paths emit the empty cut set; harness asserts consistency |
| F-1 | SCRAM cross-check (raw mode) | Demo CCF sequence differed ×1.6 between engines | Alpha-factor convention: SCRAM non-staggered vs our staggered default — both correct | Documented with reproduction (§5.4); `testing:` field selects convention |
| D-4 | Design review for uncertainty propagation | `parameters.yaml`, `house-events.yaml` and `ccf-groups.yaml` had no schema definition although the schema's description listed `parametersFile`, `houseEventsFile`, `ccfGroupsFile` and FR-2 claimed every model file was schema-validated; parameter distributions had never been validated, contradicting `limitations.md` ("schema-validated") | Definitions never written; the validator only schema-checks files with a definition | `parametersFile` added and enforced; CCF `total_probability` distributions schema-checked individually; FR-2 reworded to the actual scope; house/CCF file schemas left open. **Closed in format 0.2.0** (17 November 2026): `houseEventsFile` and `ccfGroupsFile` defined with `additionalProperties: false`, `validate.py` checking both through the schema, the field orders removed from `ci/canonical.py` (D-45 with them), the schema's own description corrected, and the change published through FR-62's machinery with its migration. Demonstrated before the fix: a house event carrying `colour: red` and a CCF group carrying `colour: red` both passed `validate.py` **and** the engine with exit 0, so a misspelled field such as `defualt: true` was silently ignored and the model quantified in the wrong configuration; a `default: 7` was caught only by the engine's deserialiser, after the validator had passed. Seven mutation cases added to `test_validate.py` |
| D-5 | SciPy grid (§5.7), during development | Gamma quantile inversion failed to converge in the far lower tail (shape 500, u < 1e-177) | Newton on F(x) − u creeps when F is exponentially steep in ln x | Residual changed to ln F − ln u on the smaller tail (nearly linear in ln x there); grid and unit tests cover it. Before release |
| D-6 | Property harness uncertainty stage (seed 20260708, 8 cases) | Beta quantile inversion failed to converge for small solutions at u > 0.5 with large β, e.g. Beta(2.5, 2e4) at u = 0.56 | The symmetry swap moved the solve onto 1 − x ≈ 1, where a relative tolerance on its logarithm is unattainable in f64; the §5.7 grid had not sampled that corner | Solve for whichever of x, 1 − x is ≤ ½ (decided exactly by I½(a,b)), with the residual on the smaller tail; regression unit test over parameter families; grid extended with the family. Before release |
| D-7 | SciPy grid (§5.7), re-run after the D-6 fix | The first D-6 fix returned 0.5 for Beta(200, 1) at u = 1e-22 (true 0.776) | `1 − u` passed through the swap rounds to 1.0 for u < 2⁻⁵³, losing the target | Both tail targets carried through the swap; the smaller, always exact, drives the residual. Before release |
| D-8 | Property harness uncertainty stage (11 cases) | "CDF draws are not the sum of CD-sequence draws" | **Harness and tooling defect**: Python ≥ 3.12 `sum()` of floats is compensated (Neumaier), not the left fold the engine performs; `ci/uncertainty.py` claimed bit-identity with the engine on the same wrong basis. Engine correct | Explicit left fold in the harness and in `ci/uncertainty.py`. Before release |
| F-4 | Demo-model review of FR-24 output | RPS basic events show RAW = 0 and FV ≈ −1.5e-5 for CDF, although RPS failure obviously matters to plant risk | Not a defect: every CD sequence of ET-SLOCA requires RPS success, and RPS failure routes to the ATWS transfer, which is excluded from metrics and not followed (FR-11) — the exact importance of the model as quantified | Documented in `docs/quantification.md` and `docs/limitations.md` (transfers entry). Transfers are now followed (FR-11), but ET-ATWS is not part of the demo model, so the observation stands until an ATWS tree is added |
| D-9 | Code review while adding the partition lint | Model files could be silently ignored by every tool: entity files named `*.yml`, files in sub-directories, and (for the validator and `quantify.py`, not the engine) hidden `*.yaml` files; the manifest's `includes` index, documented as the file index and commented "CI validates that every model file on disk is indexed and every indexed file exists", was read by no tool; a missing `parameters.yaml` crashed the validator with a traceback instead of an error | Loaders use fixed directory scans (`*.yaml`, top level), Python's `glob` skips dotfiles while Rust's `read_dir` does not, and the `includes` check was never implemented | File-index lint (FR-3): such files are errors, `includes` must name exactly the loaded files, missing required files are errors; property-harness models now index `ccf-groups.yaml`; seven `test_validate.py` cases. No committed model was affected (the demo already complied) |
| D-10 | Code review while implementing transfer following; confirmed by `test_transfers.py` against the previous engine | FR-11 said transfers are "excluded from metrics", but the engine's metric sum (and end-state groups, and `consequence_report.py`'s pooling) selected sequences by end state only: a transfer sequence whose `end_state` is mapped to a metric was counted. The exclusion held only by the naming convention `XFER-…` | Membership test on the end state alone; no test ever generated a transfer (the harness had none, the demo's transfer end state is unmapped) | Transfer rows are excluded explicitly in the engine and in `consequence_report.py`; the validator warns when a transfer row's end state is mapped to a metric; hand-computed regression (`test_transfers.py`, `test_consequence_report.py`) and the harness transfer stage. The committed demo model was not affected (its transfer end state is unmapped) |
| D-14 | Timing Aralia trees while measuring garbage collection | Fault-tree Birnbaum importance (FR-6, the default output without `--prob-only`) did not finish on Aralia baobab1 (61 basic events, a 21k-node BDD quantified in 0.0 s) after 8.5 minutes | `restrict`, used once per variable, recursed over the BDD without memoization, revisiting every path of a shared DAG: exponential. The harness's small models and the demo never exposed it; the Aralia benchmark runs `--prob-only` | Birnbaum now from plan cofactors (linear per variable, no arena growth; cross-checked against the restricted-BDD reference in a unit test); `restrict` memoized; regression test on a 64-variable XOR chain. baobab1 now 0.2 s, das9701 32 s |
| D-11 | `ci/test_cli.py`, comparing `canopy report` with `consequence_report.py` | The consequence report's order of tied rows (e.g. RHR pumps A and B, equal frequencies) changed from run to run | Ties were broken by set iteration order, which follows Python's per-process string hashing: cut-set members are frozensets. Violated NFR-1 for a derived report | Ties broken by content (cut set: sorted members; event: ID); regression in `test_consequence_report.py` under six hash seeds (the previous code gives six distinct outputs). Engine output checked separately: identical over 12 runs per demo target |
| D-12 | `ci/test_cli.py`, during development of `canopy delta` | `canopy delta` reported "quantitatively neutral" for a real change when the model path went through a symlink (macOS `/var` → `/private/var`) | git reports the resolved top level; the unresolved model path's relative form climbed out of the base worktree and pointed back at the working-tree model, so "base" and "head" were the same files | Both paths resolved; a model outside the repository is refused; an internal guard refuses a base that resolves to the working tree; regression test through a symlink. Before release |
| D-13 | Documentation review while implementing FR-25 | The README stated that CI "checks dimensional consistency (rate × mission_time must be dimensionless …)", that the strict parse rejects implicit bool/octal, and that CI quantifies through MEF and SCRAM; none was true (no tool checked units per role until FR-25; the parse rejects duplicate keys and syntax errors only; CI quantifies with the Canopy engine, SCRAM is an on-demand cross-check) | Aspirational text from the design phase never reconciled with the implementation | README rewritten to describe what runs; dimensional checks now exist (FR-25). A documentation defect, logged because the rules of §1 treat overselling as worse than silence |
| F-5 | SCRAM importance leg, first run (workflow run 36250205253) | SCRAM reported importance for only a few events per tree and for none in 16 trees; the runner counted those trees as disagreements. Every value SCRAM did report agreed with ours (26 trees, max relative difference 4.8e-6) | Not an engine defect in either code: SCRAM reports importance only for events occurring in its products, and the benchmark limits products to order 1 (`-l 1`, to keep reports from reaching gigabytes) | Importance pass run separately with `-l 2`; a tree with no reported event counts as "not compared", never as agreement; coverage (events compared per tree) printed |
| F-6 | SCRAM importance leg (workflow run 36250941513) | On Aralia das9601, SCRAM's MIF is the negative of our Birnbaum for 32 events, with negative RAW values | **Reference defect** (not ours): P(top \| e) − P(top \| ¬e) computed by re-quantification equals our value (+3.344088e-2 for e10), and a negative RAW is impossible; SCRAM's importance evidently mishandles events of this non-coherent tree (both engines agree on its P(top)) | The benchmark adjudicates importance disagreements by SCRAM's own requantification with the event at 1 and 0 and reports confirmed reference inconsistencies separately from agreement; das9601 importance therefore rests on our harness and the requantification, not on SCRAM |
| D-15 | `ci/test_import_mef.py`, hand-computing a beta-factor group imported from MEF | With `testing: non-staggered`, a beta-factor group gave Q₁ = (1−β)Q_t/(1+β) and Q₂ = 2βQ_t/(1+β) instead of the documented Q₁ = (1−β)Q_t, Q_n = βQ_t (for β = 0.2, Q_t = 0.1: 0.0667/0.0333 instead of 0.08/0.02) | The engine converted a beta group to alpha factors (α₁ = 1−β, α_n = β) and then applied the testing scheme's alpha formula; the documentation (and the beta-factor model) has no testing dependence. Never exercised: the harness generates alpha groups only, and the demo's group is alpha | Beta groups always use the staggered formula, which is the beta model exactly; unit regression test for both schemes; the validator warns that `testing` has no effect on a beta group; the MEF importer no longer sets it. Models with staggered (default) beta groups are unaffected |
| D-16 | Code review of the truncated-quantification output, before commit | `--truncated` listed retained cut sets under the wrong basic-event names (and computed their listed probabilities from the wrong events); P(top) bounds were unaffected | The truncation ZBDD used the basic-event index directly as its variable, while `Zbdd::enumerate` decodes variables with the prime-implicant literal encoding (event v as 2v, its negation as 2v + 1), halving every index | Truncation adopts the literal encoding (positive literals only; asserted when building the lower-bound BDD); the harness's truncation stage compares retained sets by event name against the oracle. Never released |
| D-17 | Investigating why a reorder-stage statistic (FR-35) varied between two identical harness runs | `--order rdfs` on event trees was not reproducible bit for bit: repeated runs of the same generated model gave different JSON in 9 of 20 cases. Results agreed within rounding, so the order stage (a 1e-12 comparison) could not see it. Violates NFR-1 for FR-33 on event trees | The event-tree path listed each row's functional-event tops by iterating a hash map, and `preorder_reverse` numbers variables in visiting order, so the numbering — hence the BDD, hence the last bits — followed Rust's per-process hash seed | Tops listed in sorted functional-event order, as the compile loop already did. The harness now requires three runs of every non-default variant (rdfs, forced reordering, both) to be byte-identical; the pre-fix engine fails that in 36 of 60 cases. Default outputs unchanged (158 of 158 byte-identical to the previous engine). In `main` since commit b79cd5d (FR-33); no release affected (v0.2.0 predates it) |
| D-18 | Benchmarking the shared compiler (FR-38) before commit | With one compiler per event tree, a 32-row tree peaked at 9.9 GB against 2.7 GB with a compiler per row | Once every functional-event top was cached, later rows compiled no gate, so they reached no collection safe point and each row's conjunction stayed in the arena | A safe point opens every row (only cached tops are roots then); 4.2 GB against 4.5 GB afterwards. Never committed |
| D-19 | Negative control of FR-37 (selection mutated to one tree's ranking) | `quantify.py --importance-uncertainty` crashed with `KeyError` when the events it printed were not all among the drawn ones | The printout iterated the model-wide ranking and looked every event up in the combined rows; with the unmutated code the two sets always coincide, so the crash was latent | The printout skips events without draws; a wrong selection is reported by `test_importance_uncertainty.py`'s selection check instead. Fixed in the FR-37 commit |
| D-20 | Comparing exact and truncated results of the demo (FR-42), before commit | The truncated event-tree path listed the empty cut set, at the initiator frequency, for the all-success row SEQ-SLOCA-01; the exact path lists no cut set for a row ending in `OK`. A delta report between the two methods showed a spurious "new cut set"; bounds and metrics were unaffected | FR-39 replicated the exact path's cut-set listing but not its guard on the `OK` end state, and the harness's truncation stage compared the listing with the oracle's minimal cut sets row by row, `OK` rows included, so it asserted the inconsistency | One rule for both paths (`lists_cut_sets`); the truncation stage expects no listed cut set on an `OK` row and checks the retained count separately; `test_truncation.py` updated. In `main` since commit acb0ce5 (FR-39); no release affected |
| D-21 | Code review of the viewer while adding bounds (FR-42) | With results for several event trees, the viewer's header showed each metric of the first event tree carrying it, not the model-wide total (the diff mode summed correctly) | `build_data` appended every tree's metric entries and the page displayed the first entry per metric ID; the demo has one event tree, so no test or use could see it | `build_data` emits one model-wide entry per metric, summed over event trees (`ci/bounds.py`); regression check with two event trees in `test_truncated_pipeline.py`. Present since the viewer showed metrics; affects multi-tree models only |
| D-22 | A negative control of FR-44 (`quantify.py --one-process` mutated to drop the engine flags) that should have failed the configuration check of `test_multi_tree.py` and did not | The test fixture declared its named configuration under `model:` instead of at the top level of `model.yaml`; every tool ignored it silently — the validator passed the model, `quantify.py --configurations` quantified zero configurations — so the check compared two empty results. A user making the same slip would get no configuration results and no error | `model.yaml` has no JSON Schema, and neither the validator nor the loaders checked its keys | The validator rejects unknown top-level, `model:` and risk-metric keys of `model.yaml` (two `test_validate.py` cases); the fixture fixed and its configuration check made non-vacuous (it asserts the configuration's hand-computed effect); the control, rerun, fails 3 checks. No committed or importer-generated manifest used an unknown key |
| F-7 | Re-running performance measurements after FR-37 | Timings measured for FR-35 (and a first FR-38 benchmark) were inflated: two nus9601 experiments started with a one-hour Python timeout had left their engines running for three hours, orphaned, holding CPU and 17 GB of swap | Not a software defect: the timeout killed the `/usr/bin/time` wrapper, not the engine it had started | Processes killed; every figure re-measured on an idle machine and corrected (reordering about 7× slower over the Aralia suite, not 6×; peak memory lower on 16 trees, not 21; shared compiler 10% faster, not 3×); results were unaffected. Long runs are now started without an intermediate wrapper |
| D-23 | Aralia spot check of the relative cut-off (FR-47), before commit | das9209 at R = 1e-6: the estimation pass at 1e-20 retained cut sets with union 8.05e-14, but the final pass at the derived cut-off 8.05e-20 — coarser than the estimation pass — retained none and reported a lower bound of 0: correct (no cut set reaches R × P(top) there), but the finer, already computed pass was thrown away | The final cut-off was R × L without comparing it with the estimation cut-off | The cut-off is min(R × L, the estimation cut-off), and the estimation pass is reused when it is that fine; the hand test covers both cases (reused at R = 0.5 and 0.1, a second pass at R = 0.01). Never committed |
| D-24 | The same spot check (a run of das9209 that would not finish) | `--truncated` with FR-46's default budget could run indefinitely: das9209 at cut-off 1e-20 did not finish in 120 s (2 s with `--upper-budget 0`, 0.1 s after the fix); bounds were never wrong, only unobtainable | FR-46 split the lost terms with `Zbdd::truncate`, whose recursion is path-dependent and not memoized: on a lost set with astronomically many products (a small ZBDD), its time follows the number of products. The node budget bounded the BDD, not this work; the harness's small trees and the Aralia suite at 1e-10 never produced such a lost set | The split uses `Zbdd::split_within`, which stops after 4 × budget recursive steps (the bound keeps the best value found so far, never looser than the sum bound); a unit test splits 2^60 products in a 120-node ZBDD within 10,000 steps, and exactly on 2^12 — without the limit it does not finish (negative control). In `main` since commit 2571fd9 (FR-46); no release affected |
| D-25 | Property harness, GC stage (seed 20260708, 4 cases), before commit | With FR-50's one-sweep cofactors, event-tree output was no longer byte-identical with collection forced at every safe point (importance and Birnbaum differing in the last bits) | `prob_plan` ordered the plan's nodes by node number, and the sweep's top-down pass sums a node's reach over its parents in plan order; a collection renumbers nodes, so it changed the summation order. The per-variable passes compute each node from its children only and never depended on the order | `prob_plan` lists nodes in post-order of a depth-first walk from the root (low child first): an order fixed by the function's structure. Probability and per-variable values are unchanged bit for bit; a unit test builds one function in two orders (other node numbers) and requires the same plan and bit-identical cofactors; the GC stage passes. Never committed |
| D-26 | Code reading while profiling the cut-set time of the 32-row benchmark | A capped listing (`--mcs-limit`, default 1000) was the first N cut sets of a depth-first walk of the BDD (or ZBDD), sorted afterwards — not the N most probable, as the documentation ("most probable first, up to `--mcs-limit`") and the reports ("dominant cut sets", ranked tables, the PR comment's cut-set diff) implied. On Aralia, with the default limit: baobab2 (4,805 cut sets) listed none of the 395 above the 1000th probability, a 1e-4 cut set among them, while listing cut sets of 1e-12; jbd9601 (14,007) missed a cut set of probability 1e-2. Probabilities, bounds and importance were never affected (they do not use the listing) | `enumerate_paths_upto` / `Zbdd::enumerate` stop at N in traversal order; every test and the harness quantified with a limit above the count, so the cap was never exercised | Capped listings come from a best-first search for the N most probable (`Bdd::top_paths`, `Zbdd::top_products`, bound = each node's best completion), exact up to floating-point ties; below the cap the listing is unchanged. Unit tests against brute force (200 families of products, 600 random coherent functions), and the harness lists every case's cut sets, prime implicants and event-tree rows with a cap below their count. On the four Aralia trees above, every cut set above the N-th probability is now listed. Present since the first release |
| D-27 | Running the MEF importer on every input bundled with SCRAM (FR-51 work) | Two kinds of valid input crashed the importer with a Python traceback instead of importing or being refused: a house event without `<constant>` (`AttributeError`; MEF's default is false — SCRAM's `set_house_event.xml`, `missing_bool_constant.xml`) and a file with no fault tree at all (`IndexError`; every event-tree-only file, e.g. `bcd.xml`) | The importer read `<constant>` unconditionally and labelled `FT-MAIN` after the first fault tree | A missing constant imports as false; an event-tree-only file imports (its functional-event gates are the roots). The SCRAM-suite sweep (§5.9) imports every bundled input and fails on any traceback; hand fixtures for both cases in `test_import_mef.py` |
| D-28 | Code reading while extending the MEF importer (FR-51) | Two event trees that each had a functional event of the same name collecting a formula other than a gate reference shared one pass-through gate `GT-FE-<name>`, and the second tree's formula replaced the first's silently: a tree whose sequence collected basic event c (0.1) quantified it at 0.3, the probability of the other tree's d, and the imported model validated without error | The gate's ID came from the functional-event name alone through the memoizing name map, which returns one ID per name | Pass-through gates are keyed by (event tree, functional event), the second becoming `GT-FE-<name>-2`; hand fixture (two trees, 0.1 and 0.3) in `test_import_mef.py`, and a mutant restoring the old key is caught. Present since event-tree import (FR-15); no SCRAM-bundled model repeats such a name |
| D-29 | Probing the CCF range checks added to the MEF importer (FR-51) against hand-written Canopy models | A CCF group whose factors or total probability lay outside [0,1] could validate and quantify to an impossible result without any error: on the demo, alpha factors 1.05 and −0.05 (summing to 1) validated cleanly and gave the ECCS pump combination event probability −6e-5 and FT-ECCS-INJECTION P(top) = −4.42e-5; a total probability of 1.5 validated cleanly and gave members 1.468 and P(top) = 2.11. A beta outside (0,1) was flagged by the validator but quantified by the engine | The validator checked the alpha factors' count and sum, not each factor's range, and never the total probability; the engine checked each basic event's own resolved probability, but not the group factors and total from which the members' and combination events' probabilities are recomputed at expansion | The engine refuses at expansion any factor or total probability outside [0,1] (NaN included); the validator reports each alpha factor and each literal or parameter-resolved total probability outside [0,1]. Engine unit test (six refusals, the bounds 0 and 1 accepted) and two validator mutation cases (57); four mutants removing one check each are caught. Present since CCF support (FR-10); the demo model and every test model are unaffected. The Monte Carlo path already clamped sampled probabilities above 1 and reported the count |
| D-30 | Running the validator on a model directory that a refused import had not created (FR-51 work) | `validate.py` given a model directory or schema path that does not exist crashed with a Python traceback (`FileNotFoundError` in the file-index lint) instead of reporting an error | `main` opened the paths without checking them | A missing model directory or schema is reported as one error in the usual format (exit 1), and a wrong argument count prints the usage (exit 2); a `test_validate.py` case (58), which the previous validator fails with the traceback |
| D-31 | The SCRAM-suite sweep (§5.9), during FR-52's development, before commit: the run, 18 s before, did not finish in 10 minutes | The importer looped forever on SCRAM's `cyclic_parameter.xml` (three parameters aliasing each other in a cycle) instead of refusing it | The new code that follows parameter aliases to find a distribution had no cycle check, and ran before the evaluator, which has one | Alias chains are checked for cycles ("parameter cycle: ..."); a `test_import_mef.py` refusal case on a cycle reached through a basic event; every subprocess of `scram_suite_regression.py` and of `test_import_mef.py` has a timeout, so a future hang fails the run instead of stalling it. Never committed |
| D-32 | Code reading while adding distributions to the MEF exporter (FR-53) | In raw CCF mode the exporter wrote every beta-factor group's factor at level 2; MEF puts the beta factor at the level equal to the group size, so a group of three or more members was invalid MEF (SCRAM's own tests reject it: `beta_ccf_level_error.xml`), and since FR-51 Canopy's importer refused it too | The level was a constant written for the two-member case; the harness generates alpha-factor groups only, and Canopy's importer ignored the level before FR-51, so the round trip of a larger beta group passed by accident | The level is the group size; `test_export_mef.py` exports a three-member beta group at level 3 and round-trips it (P(top) to 1e-12), and a mutant restoring level 2 is caught. Present since raw CCF export (FR-14) |
| D-33 | Code reading while planning the export of transfers (after FR-53) | The MEF exporter ignored per-sequence `house_events` overrides: it wrote the row as if its house events kept their defaults, without a warning, so the consuming engine (and Canopy's own importer) quantified a different row | `emit_event_tree` never read the field; no exported model had carried an override (the demo, the harness's base cases and the SCRAM cross-check's models have none) | Exporting a model with a per-sequence override is refused with the row named; `test_export_mef.py` checks the refusal and that the same tree without the override exports, and the previous exporter fails it (it exits 0). Present since event-tree export (FR-14) |
| D-34 | The MEF transfer round trip added to the property harness (FR-54), before its commit: 8 of 60 cases failed | The importer refused an event tree without forks ("no fork; Canopy event trees need at least one functional event"), although Canopy validates and quantifies such a tree and exports one itself when a tree's only row bypasses every function; Canopy's own export could not be imported back | The refusal (FR-51) rested on an assumption about the Canopy format that was never checked | A tree without forks imports as one row with an empty path and no functional events; a `test_import_mef.py` case (a linked tree reduced to one sequence, hand-computed) and the harness stage; restoring the refusal is caught by both. No result was ever wrong: the import failed loudly |
| D-35 | The first workflow run of the FR-55 uncertainty cross-check (run 36935884210, 40 cases), before its commit: 6 of 40 cases failed | Sequences whose probability is nearly deterministic (standard deviation 1e-20 to 1e-6) were compared with a tolerance of 5 standard errors alone, while SCRAM reports means to 6 significant digits: 0.9999975 printed as 0.999998 is 40 standard errors away. Every failure was within SCRAM's rounding; no disagreement | A defect of the new cross-check, not of either engine: the point-probability comparison already allowed for the 6-digit report, the new one did not | The tolerance adds SCRAM's report precision (2e-5 relative, as for point probabilities) to the 5 standard errors; the 100-case rerun passes. Never committed |
| D-36 | The synthetic full-scope benchmark (FR-57), during its development: `--truncated` aborted on PSA-shaped trees of 5,000 events and more ("memory allocation of 2281701392 bytes failed" under a 4 GiB cap, at cut-offs as coarse as 1e-6) | The lower bound converted the whole retained set to a BDD with no budget (FR-34). A union of short cut sets need not have a small BDD in any variable order: its size is exponential in the order's cut-width, and cut sets that cross-link events — as shared support systems do — leave every order wide; 543 retained cut sets of order 2–3 over 193 events exceeded 55 million nodes ordered by frequency and 17 million with each cut set's events kept together, as well as in the ZBDD's discovery order | FR-56: the retained-union BDD within a node budget, with the partial union, degree-2 Bonferroni and single-cut-set lower bounds and the min-cut upper bound as rigorous fallbacks. Wherever the union fits, results are byte-identical to the previous engine (12 cases: demo fault and event trees, relative cut-off, synthetic trees). Truncation (FR-34) was added after v0.2.0: no release affected |
| D-37 | The same benchmark, at full scope (39,448 events), after D-36's fix: aborted in `Zbdd::nonsupersets` ("memory allocation of 4563402768 bytes failed") | Filtering the lost terms before summing them (minimize, drop supersets of retained cut sets) ran with an unbounded operation cache over a lost set of that size | FR-56: `minimize_within` / `nonsupersets_within` with a step limit (16 × the lower budget) and the operation cache dropped at 2²⁴ entries — a limit of 4 × the budget left two Aralia trees (edf9204, edfpa14o) unfiltered, with an error bound up to 40 times larger, and an uncapped cache at 16 × doubled full-scope memory to 4.2 GB; filtering only tightens the error bound, so when it does not fit the lost terms are summed as recorded (`truncation_error_filtered: false`); only completed results enter the cache. Unlimited, the functions are the previous ones. No release affected |
| D-38 | Property harness (seed 20260708, case 30), on the FR-56 lower-budget run, before its commit: "upper 1.0204793676749e-09 above the rare-event sum plus the error bound 0.0" | The min-cut upper bound was computed as 1 − Π(1 − P(Cᵢ)): for cut sets near 1e-10 every factor rounds and the subtraction cancels, leaving an absolute error near 1e-16 — 1e-7 relative at 1e-9, in either direction, so the bound could also have fallen below the union it bounds | Computed as −expm1(Σ ln1p(−P(Cᵢ))), accurate to a few ulps, and never above Σ P(Cᵢ); unit test `min_cut_bound_is_accurate_at_small_probabilities` (the direct form fails it); the harness's rare-event check is what caught it. No release affected |
| D-39 | Code review of the engine and validator (12 Nov 2026), reproduced on the demo model | (a) A basic event listed in two CCF groups validated with 0 errors, and FT-ECCS-INJECTION then quantified to 2.28e-4 or 3.96e-4 from one run to the next; a member listed twice in one group was accepted too. (b) A vote gate with k above its number of inputs validated with 0 errors and was quantified as a gate that never fails | (a) CCF expansion replaces a member's probability by its group's independent part and iterated the groups in hash order, so the last group expanded won; nothing checked membership. (b) `atleast` with k > n is constant false (k = 0 constant true); neither the schema (k >= 1 only), the validator nor the engine compared k with the inputs | Engine: groups expanded in ID order, a basic event in two groups or twice in one refused; every gate's vote k checked at load (1 <= k <= n), on the exact and truncated paths. Validator: the same three rules. Unit tests, 4 `test_validate.py` cases, `test_failure_models.py` through the CLI. Releases v0.1.0–v0.3.0 affected for such (invalid) models only; no committed model has either |
| D-40 | The same review | The periodic-test unavailability 1 − (1 − e^(−x))/x, x = rate × interval, computed in that form: 1.3e-5 relative error at x = 2.4e-6, 1% at 1e-7, 21% at 1e-8, 57 times too large at 1e-9, negative at 1e-10 (then refused as "outside [0,1]"). 1 − e^(−λt) the same way: 1e-7 relative at λt = 1e-9 | Catastrophic cancellation: both subtract numbers that agree to about x. The code comment claimed float precision "for any realistic rate × interval"; passive components (1e-9/h and below) tested monthly are realistic | −expm1(−λt); the periodic-test average summed from its alternating series below x = 0.5 (closed form with expm1 above). Engine and one shared Python copy (`ci/failure_models.py`, replacing three), bit for bit equal; checked against exact rational arithmetic (worst relative error 3.6e-16). Probabilities of `rate-mission` and `rate-periodic-test` events change in their last digits (relative 1e-10 or less at λt >= 1e-6): the demo model's metrics are unchanged to 12 digits. Releases v0.1.0–v0.3.0 affected at small λt |
| D-41 | The same review | Compiling a k-of-n vote gate took time exponential in n: 12-of-24 0.37 s, 13-of-26 1.1 s, tripling every two inputs (a 20-of-40 would not finish), for a BDD of a few hundred nodes | `Bdd::atleast` recursed over (index, still needed) without a memo: it walked every path of that lattice; the apply cache made each step cheap, not the number of steps | Memo on (index, needed): each state built once (20-of-40 instant, same nodes in the same order, so results and node counts are unchanged). The truncated path's vote construction already had one. Releases v0.1.0–v0.3.0 affected (performance only) |
| D-42 | The same review | The validator reported 0 errors on CCF groups the engine then refused: MGL, an unknown model name, a misspelt testing scheme, alpha factors summing within 1e-2 but not 1e-3 of 1, more than 8 members | `ccf-groups.yaml` has no schema, and the validator's hand-written checks did not mirror the engine's (`expand_ccf`, `group_alphas`) | The validator applies the engine's rules and tolerance; 5 `test_validate.py` cases. No wrong result: the engine refused |
| D-43 | The same review | The text report of a truncated fault tree whose lower bound is the Bonferroni bound (FR-56) described it as "the most probable cut set alone" | The report's `match` had no arm for `bonferroni` (the JSON field was right) | Arm added. Text output only; added with FR-56, after v0.2.0 |
| D-44 | `ci/test_canonical.py`, while the canonical writer (FR-59) was being written | A string holding DEL (U+007F) was written raw inside double quotes, which no YAML reader accepts: the canonical file could not be read back | Quoting used JSON's escapes, which leave DEL, the C1 controls, U+2028/9 and U+FEFF as they are; YAML requires them escaped | Every character outside YAML's printable set is written as `\xNN`, `\uNNNN` or `\UNNNNNNNN`; the awkward-strings test holds the case. Found before the first commit of the writer: no release affected |
| D-45 | The exactness check of the SQL projection (FR-60), while it was being written: `house-events.yaml` came back from the database with `provenance` before `default` | The canonical form (FR-59) left the fields of house events and CCF groups in the order written: the same data had as many canonical texts as orders, against the requirement's "one written form". No result was affected (key order is not data for either reader) | The writer takes field order from the JSON Schema, and house events and CCF groups are checked in code, not by schema; the smallest-object rule found no object and fell back to "keep the order" | Their objects (and the factor-uncertainty block) are declared in `ci/canonical.py` (`UNSCHEMED_OBJECTS`), in the order of the documentation; `test_canonical.py` rewrites a shuffled house event and CCF group into the one form. The committed model already had its fields in that order; `house-events.yaml` and `ccf-groups.yaml` lose one blank line each (layout only: `provenance` is now known as a field, not an entity). Canonical form was never in a release. **Superseded in format 0.2.0** (17 November 2026): both objects are defined in the JSON Schema, so their field order comes from the schema like every other object's and `UNSCHEMED_OBJECTS` is gone; the canonical text of both committed models is unchanged by the move (D-4) |
| D-46 | `test_sql_results.py`, while FR-61 was being written: a results file with a sequence listed twice was refused, as intended, but the earlier results tables were gone | A refused results load was not all-or-nothing: the `r_*` tables had been dropped and not restored. Never in `main` | Python's `sqlite3` opens its implicit transaction only before data statements: the `DROP TABLE` / `CREATE TABLE` statements ran outside it, so `with db:` rolled back the inserts but not the drops | The load opens the connection with `isolation_level=None` and brackets the whole replacement in an explicit `BEGIN` … `COMMIT`, `ROLLBACK` on error (SQLite's DDL is transactional); the test compares every `r_*` table before and after each refusal, and a mutant that commits instead of rolling back is caught. `sql_projection.load` is not affected (it writes a new file and removes it on failure) |
| D-47 | `ci/test_viz_page.py`, the first browser test of the viewer's page, while FR-64 was being written | In Chromium, clicking a gate, basic event or sequence did nothing: no details, no selection, and double-click did not fold a gate. Present in the viewer of v0.2.0 and v0.3.0. No quantified result is involved (the viewer displays; the data it embeds is tested separately) | The diagram called `setPointerCapture` on `pointerdown` to pan; with the pointer captured, the browser dispatches the following `click` to the capturing `<svg>`, not to the node under the pointer. The page logic had only been checked by hand (stated in `limitations.md`), evidently in a browser or at a time where the click still reached the node | The pointer is captured only once the pointer has moved 4 px (a drag has started); a click never captures. The browser test clicks and double-clicks a node and checks the details, the selection and the fold, and runs in CI (validate job); a mutant that captures on `pointerdown` is caught |
| D-48 | `ci/property_test.py` (seed 20260708, 5 of 60 cases), the first full run of the block bound (FR-70) | The bound came out below the union it bounds — by 8e-12 relative on case 24, where every block's union was exact and the blocks were independent, so the bound should have reproduced the union. Never shipped: found before the requirement's first commit | The blocks were combined as 1 − Π(1 − P(Gⱼ)) directly. With block probabilities around 1e-6, Π(1 − P) sits within an ulp of 1, so the subtraction keeps about five significant digits of a result of that size — the cancellation D-38 had already removed from the min-cut bound over single cut sets, reintroduced one level up | The blocks are combined by `min_cut_upper` itself (the block bound *is* the min-cut bound, over blocks), which sums ln1p and takes expm1, and the result is rounded outward by 8 ulps so that it stays above the union even where the blocks reproduce it exactly. The harness's own reference had the same cancellation and was rewritten the same way; it now checks on every lower-budget run that the reported bound lies between the oracle's retained union and the min-cut bound over single cut sets (60 cases: 25 runs through blocks, 56 blocks, all exact) |
| F-8 | Investigating an apparent memory regression while measuring FR-46 | edf9204 truncated at 1e-10 was recorded at 1.3 GB peak on 26 Sep; engines of every commit since, including the FR-34 commit and HEAD, measured 2.4–3.4 GB on 29 Sep, the same binary varying by up to 0.8 GB between runs, all with identical results | Not a software change: macOS's `ru_maxrss` (read by both `/usr/bin/time` and `aralia_regression.py` through `wait4`) counts resident pages, which depend on the machine's memory pressure and compression at the time | Memory figures in this report are indicative, from one machine; a memory comparison is only made back to back on an otherwise idle machine, and a difference smaller than the run-to-run spread is not reported as one |
| F-9 | Evaluating roadmap item "reuse row conjunctions" after FR-49 | A memo of the event-tree row loop's conjunctions and negations by operand handles (cleared at every collection) reused 125 conjunctions on the 32-row benchmark over five large subtrees of Aralia edfpa14q, with byte-identical output — and the same time, 8.3 s with `--prob-only` either way | Not a defect: repeated ANDs of the same handles are already served by the BDD's apply cache; the time of that benchmark lies elsewhere (without `--prob-only`, in minimal cut sets and importance) | Not adopted (code that saves nothing is not kept); the limitation is described as it is |
| F-10 | Choosing the v0.3 exit benchmark (FR-57) | On random trees with the published benchmark parameters (AND, OR and k-of-n weighted 1:1:1, 3 children per gate, 0.3 and 0.1 shares of common events and gates, probabilities 0.01–0.05), the exact BDD fails from 1,000 events on every seed (§5.11), and top probabilities range from 1.4e-8 to 0.55 between seeds — below 6e-14 on one 1,000-event tree, where truncation retains no cut set above 1e-20 within 3.4 GB. At cut-off 1e-8, truncation completes on all nine trees but retains nothing on 4 of the 6 of 1,000–5,000 events (bounds [0, upper]); OR-dominated variants land near 1 | Not a software defect: deep random DAGs with nested AND and k-of-n gates have minimal cut sets of order 15 and more, unlike a PSA. Incumbent codes behave alike on them (INL's SAPHSOLVE/SCRAM report on the same generator parameters: SAPHSOLVE timed out from 2,000 events, SCRAM ran out at 4,950) | The v0.3 exit is assessed on the `psa` structure, whose cut sets have the orders and dependencies of a linked fault-tree PSA; the `random` structure stays in the benchmark as a reported stress case (§5.11) |
| F-11 | Re-running §5.4/§5.5 for v0.3.0 (crosscheck workflow run 40592263523 on `a4e2772`) | The SCRAM build step failed before any comparison ran; the same workflow had built SCRAM on 13 Oct (run #11) | Not a Canopy defect: `ubuntu-latest` moved to the Ubuntu 26 runner image on 19 Oct 2026, where SCRAM's pinned 2018 sources no longer build | The cross-check job runs on `ubuntu-24.04`, pinned, as the SCRAM commit already is; the v0.3.0 evidence comes from the re-run on that image. Since v0.3.0 every workflow (`psa.yml`, `synthetic.yml`, `crosscheck.yml`) runs on `ubuntu-24.04`, so a later image migration cannot change the evidence unnoticed; moving to a new image is a deliberate change with a green run |
| F-12 | Writing the editor entry points (FR-68) | `schema/psa-model.schema.json` says in its own description that each file is validated against "basicEventsFile, faultTreeFile, eventTreeFile, parametersFile, houseEventsFile, ccfGroupsFile", but the last two do not exist: house events and common-cause groups are checked entirely in `ci/validate.py` (which is also why their field order has to be declared in `ci/canonical.py`, D-45) | The schema was written before those two kinds grew their rules, and the description was not brought back into line when they ended up in code | Not a defect of any result: no file is left unchecked, and the description is not a rule. **Closed in format 0.2.0** (17 November 2026), the way the entry said it should be: the two definitions written, `validate.py` checking them through the schema, `canonical.UNSCHEMED_OBJECTS` dropped, the description corrected, and the whole change published as a new format version with its migration (D-4, which this finding had rediscovered from the other end) |
| F-13 | Mutation testing of the event-tree culling (FR-69), before it was merged | Nine mutants were written for the new page logic and the browser test caught six. Two real ones survived: a culler keeping only the items whose *near* edge is inside the viewport — which drops an item hanging more than the 120-pixel margin outside it, a sequence chip being 178 pixels wide or more — and a minimap painting no sequence at all. A ninth mutant (the threshold at which the page states its sequence count) proved equivalent: it changes nothing observable on either tree the test opens | The checks as first written did not pin those behaviours down: the audit positions all left any overhanging chip within the margin, and the minimap check counted every painted pixel, which the translucent view frame alone satisfies | Not a defect of the viewer: both mutants are faults the test should have caught and did not. Two checks added in the same commit — an audit with a chip cut by the left edge, 150 pixels of it outside, and a count of the minimap pixels below the part in view — and the equivalent mutant replaced by one that changes the stated count itself. Nine of nine now caught |
| F-2 | Aralia benchmark | Three SCRAM "timeouts" in the first pass | SCRAM report files embed full product listings, reaching gigabytes on large trees; disk exhaustion, not solver limits | Benchmark passes `-l 1` (truncates listing; BDD probability unaffected — verified before adoption); two cases converted to AGREE |
| F-3 | SciPy comparison, during development | 11 of the 27 special-function reference values in the first draft of the unit tests were wrong beyond test tolerance (5 more differed only in the last digit) | Values typed from memory rather than computed | All reference values recomputed with SciPy and labelled with their source; §5.7 made a standing, regenerable leg so reference values are never hand-typed |

Two observations this log supports: the randomized harness found real
defects that 13 hand-written unit tests and a full-model brute-force
comparison had not (D-2, D-3), and anomalies were root-caused in both
directions — twice the reference was wrong, not the engine — which is the
discipline that keeps a validation suite honest.

---

## 8. Requirements traceability matrix

| Req | §4.1 static | §4.2 unit | §5.1 brute force | §5.2 harness | §5.4 SCRAM | §5.5 Aralia | §5.6 round trip |
|---|:-:|:-:|:-:|:-:|:-:|:-:|:-:|
| FR-1 | ✓ | ✓ | | ✓ | | | |
| FR-2 | ✓ | | | ✓ | | | |
| FR-3 | ✓ (+ `test_validate.py` mutations, partition lint vs brute force) | | | ✓ | | | |
| FR-4 | | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| FR-5 | | ✓ (+ best-first listing vs brute force, D-26) | | ✓ (+ listing limit: 19 fault trees, 28 prime-implicant listings, 82 rows) | | ✓ (capped listings hold every cut set above the N-th: baobab2, das9208, isp9603, jbd9601) | |
| FR-6 | | ✓ | | ✓ | | ✓ (vs SCRAM MIF: 34 trees, 3,730 events) | |
| FR-7 | ✓ (k outside 1..n: 2 `test_validate.py` cases, D-39) | ✓ (+ `atleast_is_polynomial_and_exact`: 20-of-40 in under 2,000 nodes, equal to the AND/OR form for 3-of-6; `vote_gates_need_k_within_their_inputs`; `test_failure_models.py`: 20-of-40 = the binomial tail, k above n refused on the exact and truncated paths) | | ✓ | | | |
| FR-8 | | ✓ | | ✓ | ✓ | ✓ | |
| FR-9 | | | ✓ | ✓ | ✓ | | |
| FR-10 | ✓ (factor and total-probability range, 2 `test_validate.py` cases, D-29; membership, size, model, testing scheme and the engine's alpha-sum tolerance, 7 cases, D-39, D-42) | ✓ (+ every out-of-range factor and total refused, the bounds 0 and 1 accepted, D-29; `a_basic_event_belongs_to_at_most_one_ccf_group`, and the same refusals through the CLI in `test_failure_models.py`, D-39) | ✓ | ✓ | ✓ | | |
| FR-11 | | ✓ (`test_transfers.py`) | ✓ | ✓ (+ transfer stage) | ✓ (own rows) | | |
| FR-12 | | ✓ (`test_transfers.py`) | ✓ | ✓ | | | |
| FR-13 | ✓ (partition lint; numeric sum in `quantify.py`) | | ✓ | ✓ | | | |
| FR-14 | | | | | ✓ | | ✓ |
| FR-15 | | ✓ (`test_import_mef.py`) | | ✓ (MEF round trip, 75 per run) | | ✓ | ✓ |
| FR-16 | exercised on every PR; engine-neutrality property per §6 | | | | | | |
| FR-17 | | ✓ (+ `periodic_test_is_accurate_at_small_products`, `mission_is_accurate_at_small_products`; `test_failure_models.py`: both against exact rational series over 18 products from 1e-18 to 2, worst relative error 3.6e-16, and the engine equal to `failure_models.py` bit for bit on 54 events, D-40) | | | | | |
| FR-18 | `ci/test_consequence_report.py` hand-computed fixture (§4.2) | | | | | | |
| FR-19 | `ci/test_import_riskspectrum.py`: hand-computed unit checks + demo round trip to 1e-12 + cross-check PASS/FAIL (§4.2) | | | | | | |
| FR-20 | | ✓ | | ✓ (exact expectations) | | | |
| FR-21 | | ✓ | | ✓ (rerun, partition, fold) | | | ✓ (RS import: identical draws) |
| FR-22 | ✓ (negative tests) | ✓ | | ✓ (variants validate) | | | |
| FR-23 | exercised on every PR (§6); paired-band arithmetic not independently recomputed | | | | | | |
| FR-24 | | ✓ | | ✓ (every event, every end state) | | | |
| FR-25 | ✓ (4 `test_validate.py` cases) | ✓ (+ `test_units.py`, 168 combinations) | | | | | |
| FR-26 | `ci/test_cli.py` (§4.2); `canopy verify` exercised by use | | | | | | |
| FR-68 | ✓ (`ci/test_editor_support.py` in the validate job and in `canopy verify`; `docs/editor.md` states what the editor does not check) | ✓ (`ci/test_editor_support.py`, 15 checks) | | | | | |
| FR-67 | ✓ (`ci/test_site.py` in the validate job and in `canopy verify`: the site builds, is deterministic, and no link dangles) | ✓ (`ci/test_site.py`, 21 checks, including the link rewriting on its own) | | | | | |
| FR-66 | ✓ (the validate job validates `reference/`, canon-checks it and checks its templates, and `canopy verify` does the same; `reference/README.md` states the status of the data set and every simplification, `docs/reference-model.md` what the model is and is not evidence of) | ✓ (`ci/test_reference_model.py`, 24 checks, 7 injected model mutants behaving as expected, §4.1) | | | | | ✓ (MEF export and re-import of the whole model with `--expand-ccf`: all 65 sequence probabilities to 1.4e-16; the SQL working copy byte for byte) |
| FR-65 | | ✓ (`test_relative_cutoff.py`, 25 checks, 21 of 21 mutants of the orchestration caught: a two-tree model whose trees differ by 100 in frequency — cut-offs equal to R × L / f_t and 100 apart, L ≤ exact CDF ≤ upper bound, every exact cut set of frequency ≥ R × CDF listed and the listing exactly the cut sets at or above each tree's cut-off, against the exact run; R = 1e-9 retaining all 26 cut sets; R = 0.5 repeating the pass down to 5e-7 and reusing it (engine runs counted); several metrics, `--relative-to`, a zero metric, an unknown metric; eight command-line refusals before any engine run; the order limit on every pass) | | ✓ (relative cut-off stage, every coherent event tree, R = 0.3, 1e-2, 1e-5, against the brute-force oracle: reference ≤ exact CDF, exact CDF within the bounds, every oracle cut set of frequency ≥ R × CDF retained — 81 runs at seed 20260708, cut sets dropped in 124 rows, the estimation pass repeated in 33 runs, 3 runs on a model whose CDF is zero) | | | |
| FR-64 | ✓ (`test_viz_page.py --require` in the validate job, headless Chromium) | ✓ (`test_viz_page.py`, 32 checks, 20 of 20 mutants of the fault-tree page logic caught: small trees whole with IDs, click → details and selection, double-click fold and unfold, event tree, diff rings in both kinds of diagram; a 10,013-instance tree laid out whole with under 200 elements in the page, opening at scale 0.12 as rectangles, minimap shown and painted; culling complete and sound at five places (view set in the middle, a node at each of two opposite corners, after a drag, after a minimap click), the drag moving the view by its length, a minimap click centring the view on the point clicked (checked to a few pixels on a small tree zoomed in); the budget folding repeats, the note, unfolding by double-click; no page error) | | | | | |
| FR-69 | ✓ (`test_viz_page.py --require` in the validate job, headless Chromium) | ✓ (`test_viz_page.py`, 13 of those checks on event trees, 9 of 9 mutants of the event-tree page logic caught: a small tree whole, one card per sequence and one for the initiating event, no minimap; a generated tree of 4,096 sequences (8,204 items) laid out whole with 552 elements in the page, the sequence count stated, opening at its head at scale 0.12 as rectangles with no card, minimap shown and painted; culling complete and sound at five places (a third of the way down, a sequence at each of two opposite corners, one cut by the left edge 150 px beyond the margin, after a drag), the drag moving the view by its length; at scale 1 every drawn item a chip carrying its sequence ID; a culled chip answering a click with its details and its selection ring; the generated model validating before the page is built. Two of the nine mutants survived the checks as first written and are what the left-edge position and the minimap's below-the-frame pixel count were added for, F-13) | | | | | |
| FR-70 | ✓ (every PR through the property harness: the upper bound on the retained union is checked against the brute-force oracle on every lower-budget run — it must contain the oracle's union and never exceed the min-cut bound over single cut sets; seed 20260708, 60 cases: 130 such runs, 25 of them through blocks, 56 blocks, all exact) | ✓ (`ci/test_truncation.py`, hand-computed: three cut sets where {A,B} and {A,C} share A and {D} shares nothing — two blocks, both exact, bound = P(R) = 0.06976 against the min-cut bound 0.069931; two disjoint 2-of-3 groups — bound = 1 − (1−0.104)(1−0.216) = 0.297536, the exact value, against the min-cut bound 0.333289; and, under a 3-node budget where no block's union fits, a bound that stays between the exact value and the min-cut bound) | | ✓ (§5.11: the bracket on the retained union 2.8% → 0.7% at full scope and 4.5% → 2.2% at 5,000 events, total width 6.6% → 4.5% and 7.3% → 5.0%, for 15–25% more time; the components and Hunter–Worsley routes measured and rejected) | | | ✓ (the demo model's quantification byte-identical: the exact path is untouched) |
| FR-71 | | ✓ (`test_import_saphire.py`, 64 checks on fixtures written from the published MAR-D layouts: the four calculation types on their Canopy failure models and units, the four uncertainty codes with their parameters derived by hand (beta alpha = 1.5 from b = 248.5 and mean 6e-3; uniform [0, 2e-2] from mean 1e-2), a transfer as a reference to the other tree's top gate, CONT, NAND, 2/3, the pass-through gate, labels and external IDs, the model's ID from `.FAD`; the import validating and quantifying to P(top) = 1.931230e-8, computed by hand from the four closed forms; the round trip a byte-for-byte fixed point after one cycle in both forms; 30 refusals by their message; 8 of 8 mutants of the importer caught — a calculation type mapped to the wrong model, the beta denominator, the uniform lower end point, the top-gate rule, an unpatched transfer, an unchecked CONT, an event-tree file ignored, a wrong time unit) | | | | | ✓ (no model in the repository changes: the importer is a new tool) |
| FR-63 | | ✓ (`test_sql_projection.py`, 97 checks in all, 24 of 24 mutants of the constraint code caught: every schema-described column of the demo database carries a constraint, the unconstrained ones being text fields of the two unschemed tables; fourteen wrong edits refused at the statement with the rule named and the tables unchanged, and each one refused by `dump` or the validator when made without constraints; a dangling parameter reference failing at COMMIT with foreign keys on, and a rename done with its references in one transaction committing; `check` reporting a dangling column reference and one inside a formula, the model directory untouched; `load` refusing an invalid unit and a dangling reference by name, `--no-constraints` loading both; the GLOB form of an ID pattern against the regular expression on 17 strings; `column_checks` on disagreeing branches; the RiskSpectrum demo conversion loading constrained and checking clean) | | ✓ (SQL stage, every case: the model loads with the constraints on and `sql check` reports nothing — 60 models at seed 20260708) | | | |
| FR-62 | ✓ (the validator refuses a model whose `schema_version` is not the current one; `test_migrate.py` in the validate job: the declared format equals the pin) | ✓ (`test_migrate.py`, 38 checks, 23 of 23 mutants of `migrate.py`, `schema_version.py` and the validator's check caught: the pin, its coverage of versions and steps, the digest blind to layout and sensitive to a property; the validator on current, unknown, missing and unquoted versions; a current model untouched; an invented 0.0.8 layout of the demo model migrated over two steps to the demo model byte for byte, dry run and diff, `--to` an intermediate version, comments kept and a dropped one reported, a step adding a file; thirteen refusals with nothing written; the command) | | | | | |
| FR-61 | | ✓ (`test_sql_results.py`, 38 checks, 22 of 23 mutants caught, the survivor equivalent — a guard that the importance helper already implies: the hand-made two-tree file row by row with hand-computed total and model-wide importance, prime implicant, followed transfer, uncertainty, truncated and mixed files; the demo results bit for bit, end states re-summed in SQL, `consequence_report.py`'s cut-set and importance tables by one query each, joins to the model's tables; replacement, `sql load` without results, `dump` unaffected and its note after an edit; thirteen refusals, the tables compared before and after; the command) | | ✓ (SQL stage, every case: the engine's event-tree results loaded beside the canonical copy; sequence frequencies bit for bit, cut-set events counted against the JSON and all found among the tree's event probabilities, end-state frequencies re-summed in SQL, `dump` still writing nothing — 60 result sets, 243 sequences, 417 cut sets, 120 end-state frequencies at seed 20260708; the engine lists no prime implicants on this path, so those rest on the hand-made file) | | | |
| FR-60 | ✓ (`sql_projection.py guard` in the validate job and in `canopy verify`: no tracked file under `.canopy/` or with a database suffix) | ✓ (`test_sql_projection.py`, 68 of its 97 checks (the others are FR-63's), 22 of 22 mutants of the projection caught: the demo model loaded and dumped is the canonical model byte for byte, in place and into an empty directory; row counts, owners, schema columns, JSON columns queried with SQLite's JSON functions; twelve SQL edits each giving exactly the expected YAML lines, the edited model valid; comments kept, a deleted one reported; thirteen refusals at dump with nothing written, `--force`, a layout-only change on disk not taken for an edit; three refusals at load and the exactness check itself with no database left; the schema layout covers every property of every entity; default path, `-dirty`, `guard` on a tracked database and a tracked `.canopy/`) | | ✓ (SQL-projection stage, every case: the canonical copy of the generated model loaded into SQLite and dumped into an empty directory comes back byte for byte, file by file, and the database holds one row per basic event, gate and sequence counted from the YAML — 60 models, 390 files, 976 such rows at seed 20260708) | | | |
| FR-59 | ✓ (`canopy canon --check` in the validate job: the 12 files of the committed model; its quantification byte-identical to the model before rewriting — `quantify.py` and FT-RHR, FT-ECCS-INJECTION, FT-RPS, ET-SLOCA with 2,000 samples) | ✓ (`test_canonical.py`, 36 checks, the field order of house events and CCF groups among them (D-45), 11 of 11 mutants of the writer caught: a hand-written canonical document covering every rule is a fixed point and a messy rendering of the same data is rewritten into exactly it; 2,023 floats read back exactly as floats; 42 awkward strings as value, list item, free text and key; 300 random documents read back as the same data with types and ID order; comments kept, `#` in strings and folded text left alone; refusals; key order of each of the schema's and manifest's objects; the command; D-44) | | ✓ (canonical-form stage, every case: each file of the generated model rewritten in canonical form is a fixed point of the writer, the copy passes the validator and FT-TEST and ET-TEST give byte-identical engine JSON; seed 20260708, 60 cases: 60 models, 390 files, 287 changed by the rewrite) | | | |
| FR-58 | §5.11 (`psa`, cut-off 1e-8, 9 models: relative width 0.19–0.67 → 0.026–0.16, at full scope 0.37–0.47 → 0.062–0.084; exact within the bounds 3 of 3) | ✓ (`budgeted_lost_terms_cover_the_dropped_products`: on 400 random pairs of families, the budgeted product is the product or None and charges its nodes, the kept set does not depend on the budget, every dropped product contains a lost term, budget 0 gives the covering terms; `bound_tests`: indexed pair sum = pair-by-pair sum, by hand and on 500 random families; `test_truncation.py`: error bound 0.021 = P(AB) + P(AC) by hand against 0.03 on covering terms, FR-46 on both, refusals) | | ✓ (truncation stage: the error bound ≥ P(union of the lost cut sets) from the oracle on every run — default budget, `--lost-budget 0` and a budget of 1 to 40 nodes — with the same retained set and lower bound and P(top) within the bounds; seed 20260708, 60 cases: 390 runs on each, the error bound smaller than the covering terms' in 115 and larger in none; 5 of 5 mutants caught — a lossy operand multiplying lost terms by the hand test and the harness, an abandoned product taken as empty and a wrong dropped block by the unit test, a pair counted at each shared event by the unit test and the harness, the pair correction dropped by all three) | | | |
| FR-57 | §5.11 synthetic benchmark, on demand (`ci/benchmark_synthetic.py`): `psa` 1,000 / 5,000 / ~40,000 events × 3 seeds at cut-off 1e-8 — 9 of 9 truncated runs completed (full scope: 39,448–40,161 events, 20,959–21,261 gates; 70–77 s and ≤ 2 GB at v0.3.0, 44–50 s and ≤ 2.7 GB since FR-58), exact within the bounds 3 of 3 where the exact BDD completed (D-36, D-37); `random` reported (F-10); every push: `psa` 1,000 events × 3 seeds in the Aralia job | ✓ (`test_generate_fault_tree.py`: both structures, three seeds — deterministic, every gate AND/OR/valid k-of-n with distinct operands, acyclic with the single root, every event used and in range, sizes as documented, import and validation, exact within the truncated bounds; refusals) | | | | | |
| FR-56 | | ✓ (`bound_tests`: Bonferroni and min-cut bounds hand-computed and bracketing the exact union on 500 random families, the min-cut bound accurate to a few ulps at 1e-10 (D-38); `step_limited_filtering_is_exact_or_none`: the step-limited minimize and superset filter exact or None on 300 random families, the cache sound after an abandoned call; `test_truncation.py`: Bonferroni and min-cut bounds worked by hand under a 1-node budget, the partial union on A ∨ 2-of-5 under a 3-node budget, budget 0 and the default = FR-34, refusals; byte-identical JSON to the previous engine wherever the union fits: 12 demo and synthetic cases, and all 43 Aralia trees at cut-off 1e-10 under 4 GiB — 39 identical, 3 non-coherent trees refused by both, nus9601 out of memory in both) | | ✓ (truncation stage: a lower-budget run per cut-off without order limit, budgets 1 / 6 / 40 in turn, each lower bound against the oracle for its method, bounds containing P(top), upper ≤ rare-event sum + error, error ≥ filtered; every candidate (`lower_bound_candidates`) against its oracle and the reported bound their maximum: seed 20260708, 60 cases, 130 lower-budget runs (exact 91, Bonferroni 39; candidates checked: Bonferroni 39, partial 13, single 39; 14 with an unfiltered error bound), the FR-34 and FR-46 figures unchanged (390 runs, 314 tighter); 6 of 6 mutants caught (harness at 31 cases, through D-38's case) — Bonferroni without the pair term and the min-cut bound as the largest cut set by all three layers, the min-cut bound in the direct form by the unit test and the harness, the partial upper bound without the cut sets outside by the hand test, an unfiltered error bound as zero by the harness, the smallest candidate chosen by the hand test and the harness) | | | |
| FR-55 | | | | | ✓ (on demand, run 36936270689: 68 transfer variants, 494 sequences; 100 uncertainty variants, 440 sequence means vs exact; D-35) | | |
| FR-54 | | ✓ (`test_export_mef.py`: link exported, transfer-only target, every row back to 1e-12 over a shared gate, absent target as a plain sequence; 1 of 1 mutant caught) | | ✓ (MEF transfer round trip: 48 variants, 310 rows, 119 followed, vs the oracle; D-34) | | | ✓ |
| FR-53 | | ✓ (`test_export_mef.py`: every distribution kind element by element, round trip identical, MC equal to rounding, pre-expanded form, refusals, D-32) | | ✓ (MEF uncertainty round trip: 48 cases, 193 rows, distributions identical and E[P] exact) | | | ✓ |
| FR-52 | | ✓ (`test_import_mef.py`: hand-computed P(top) at the means, parameters and inline distributions, rate-mission over a mission time and its multiple, both lognormal forms, a level conversion; 8 refusal cases incl. D-31; 7 of 7 mutants caught) | | | ✓ (§5.9: SmallTree and BSCU P(top), mean, standard deviation and cut sets vs SCRAM's published values, 8/8; 2 of 7 mutants caught on its own) | | |
| FR-51 | | ✓ (`test_import_mef.py`: hand-computed fixtures for split fractions, named branches, expressions, private names, two files, links, D-27, D-28; 31 refusal cases; 12 of 12 mutants caught) | | ✓ (MEF round trip through the new importer, 75 per run) | ✓ (§5.9: 22 P(top) and 13 end states published by SCRAM's tests, 30 closed forms, 295-input sweep, 140 of 141 SCRAM rejects refused; 7 of 12 mutants caught) | ✓ (42/42 unchanged through the new importer) | ✓ |
| FR-50 | | ✓ (engine unit test: 631 cofactors on 300 random BDDs vs the per-variable passes, exact zeros kept, out-of-order plans refused, plan order independent of node numbers — D-25) | | ✓ (cofactor stage: FT and ET of every case, sweep vs per-variable, 120 trees; 3 of 3 mutants caught) | | | |
| FR-49 | | ✓ (`test_house_cache.py`: truncated rows exact under overrides, 5 gates built instead of 8) | | ✓ (house-override stage: truncated rows at cut-offs 0 and 1e-3 vs oracle, 50 rows; 1 of 1 mutant caught) | | | |
| FR-48 | | ✓ (`test_viz_diff.py`: configuration edits of every status in the exhaustive diff, base values, embedded definitions; 2 of 2 mutants caught; page checked by hand in a browser) | | | | | |
| FR-47 | | ✓ (`test_truncation.py`: hand-computed estimation passes, references and cut-offs, P(top) = 0, refusals) | | ✓ (truncation stage: every cut set with P ≥ R × P(top) retained, cut-off = min(R × reference, estimation cut-off), reference vs oracle, R ∈ {0.5, 0.05, 1e-3}, 90 runs; 3 of 3 mutants caught) | | ✓ (Aralia: SCRAM within the bounds 39/39 at R = 1e-6 and 1e-9) | |
| FR-46 | | ✓ (`test_truncation.py`: hand-computed union and hybrid bounds, budget sweep, sum bound under budget 0) | | ✓ (both truncation stages: never looser than the sum bound, budget 0 = sum bound; 314 of 390 FT runs, 225 of 412 ET rows tighter; 2 of 3 mutants caught, the third — a looser valid bound — by the hand test) | | ✓ (Aralia at 1e-10: SCRAM within the bounds 39/39, 22 intervals narrower; nus9601 not narrowed) | |
| FR-45 | | ✓ (`test_viz_diff.py`: parameter and CCF edits of every status in the exhaustive diff, knock-on probability changes, cross-references; 4 of 4 mutants caught; page checked by hand in a browser) | | | | | |
| FR-44 | | ✓ (`test_multi_tree.py`: hand-computed trees, house carry-over between trees, gate counts, Monte Carlo and truncated in one process, refusals, quantify.py --one-process) | | ✓ (multi-tree stage, 128 tree results vs their own process; 4 of 4 mutants caught) | | | |
| FR-43 | | ✓ (`test_house_cache.py`: hand-computed rows, transitive dependency, override removed and restated, gate counts) | | ✓ (house-override stage vs oracle, 73 rows; shared vs per-row; 3 of 3 mutants caught) | | | |
| FR-42 | | ✓ (`test_truncated_pipeline.py`: outward printing, demo bounds around the exact run at four cut-offs, partition check on bounds, change intervals vs hand strings and 2,000 random cases, report shares; `test_truncation.py` hand partition bounds; 8 of 8 tooling mutants caught; exact outputs byte-identical) | | ✓ (partition bounds and followed rows in both event-tree truncation variants, 150 checks; 3 of 3 engine mutants caught) | | | |
| FR-41 | ✓ (`expand --check` in the validate job) | ✓ (`test_expand.py`: golden text, 2,011 floats, every refusal; 6 of 6 mutants caught; demo conversion byte-identical) | | | | | |
| FR-40 | | ✓ (`test_viz_diff.py`: exhaustive diff of 13 edits, thresholds, one-sided results; `test_cli.py` delta --viewer; 5 of 5 mutants caught; page checked by hand in a browser) | | | | | |
| FR-39 | | ✓ (`test_truncation.py`: hand-computed sequence and metric bounds, house override) | | ✓ (event-tree truncation stage vs oracle, 412 rows; 5 of 5 mutants caught) | | | |
| FR-38 | | ✓ (`test_reorder.py`: demo byte identity, forced reordering to rounding) | | ✓ (shared-compiler stage, 120 trees; 3 of 3 mutants caught) | | | |
| FR-37 | | ✓ (`test_importance_uncertainty.py`: bit identity on one tree, exact expectations on two-tree models; 5 of 5 mutants caught) | | | | | |
| FR-36 | ✓ (4 `test_validate.py` cases) | ✓ (`test_ccf_uncertainty.py`: exact Dirichlet moments, mean and variance) | | ✓ (exact expectations, 18 cases; 5 of 5 mutants caught) | | | |
| FR-35 | | ✓ (+ `test_reorder.py`) | | ✓ (reorder stage, 1402 forced compilations; 6 of 6 mutants caught) | | ✓ (42/42 with `--reorder`, every push) | |
| FR-34 | | ✓ (+ `test_truncation.py`) | | ✓ (truncation stage vs oracle MCS, 390 runs; 6 of 7 mutants caught, the 7th by a unit test) | | ✓ (SCRAM's exact P(top) within the bounds, 39/39 coherent trees, every push) | |
| FR-33 | | | | ✓ (order stage, 42/60 trees with a different BDD) | | ✓ (both orders vs SCRAM, every push) | |
| FR-32 | | ✓ (`test_appendix.py`) | | | | | |
| FR-31 | ✓ (2 `test_validate.py` cases) | ✓ (`test_configurations.py`) | | | | | |
| FR-30 | | ✓ | | ✓ (Quine–McCluskey oracle, 56 cases) | ✓ (generated non-coherent trees, complete sets) | (das9601 only; SCRAM times out on cea9601) | |
| FR-29 | | | | ✓ (exact expectations of F(x=1), F(x=0)) | | | |
| FR-28 | | ✓ (+ `test_sampling.py`) | | ✓ (exact expectations under LHS) | | | |
| FR-27 | | ✓ | | ✓ (GC stage, 180 identity checks/run) | | ✓ (das9701 2.05 GB peak, local) | |
| NFR-1 | enforced by design (§2); §5.8 cross-toolchain bit identity (CI, every push); this report regenerates from tag v0.3.0 | | | | | | |
| NFR-2 | ✓ (MGL, oversize CCF, importer scope, unknown fields — all loud errors) | ✓ | | ✓ | | | |

Coverage gaps visible in the matrix are stated in §9 rather than papered
over: FR-6 is compared with SCRAM only for events occurring in SCRAM's
order-2 products (and not on das9601, F-6); FR-16's delta *content* is exercised but not
independently recomputed; FR-17 rests on the unit test alone (the
property harness generates raw probabilities directly and does not
exercise failure-model conversion, matching how rate-mission/rate-repair
were already validated before this test existed); FR-18 rests on its own
fixture test alone and is arithmetic over numbers already validated
elsewhere in this matrix (per-sequence frequencies and cut sets), not an
independent quantification path — see `docs/limitations.md` for the
cut-set-overlap caveat on the importance figures it produces. FR-19's
round trip proves the converter against a hand-built export of the demo
model, i.e. against this repository's own understanding of the table
contract; agreement with an actual RiskSpectrum project is established
per model by `ci/crosscheck_rs.py` against that project's exported
results, and no such run has been performed yet. FR-20 is validated
exactly for **means** only: no leg checks sampled percentiles against an
exact reference (they are order statistics with no stated confidence
interval), no independent engine's Monte Carlo is compared (the MEF
exporter does not emit distributions, so SCRAM's uncertainty analysis is
not yet usable as a leg), and the harness uses `probability` events only,
so failure-model conversion under sampling rests on the shared-formula
design (the Monte Carlo path calls the same `fm_value` as the point path,
checked bit for bit at the point inputs on every run). The special
functions (§5.7) are checked against SciPy on demand, not in CI. FR-11's
transfer following has no independent-engine leg: the MEF exporter does
not carry transfers, so SCRAM compares each tree's own rows only. FR-24
rests on the unit tests and the harness: no independent engine's
event-tree importance is compared (SCRAM's importance analysis is per
fault tree), the cross-tree sum is verified against a hand-computed
fixture only (the harness generates one event tree per case), and the
PR-comment re-ranking is exercised but not independently recomputed.
FR-34's retained sets and lower bounds are checked exactly against the
oracle only on the harness's small trees; at industrial scale the check
is that SCRAM's exact value lies within the bounds — which also holds
for any wider interval, so it does not test the bounds' tightness, and
no independent engine's truncated cut-set list is compared.

---

## 9. Limitations of this V&V program

Validated scope excludes, per `docs/limitations.md`: CCF factor
distributions other than one Dirichlet per group, cut sets under
uncertainty, importance under uncertainty outside each metric's
model-wide top K or for end-state groups, CCF member- or group-level
importance aggregates, MGL CCF groups, prime implicants on trees of
das9701's size (FR-30 is validated on generated trees and das9601),
time-phased missions, MEF event-tree constructs other than
complementary forks, truncated quantification of non-coherent
logic, and exact results past the current memory boundary
(nus9601, which dynamic reordering does not bring within reach either;
for coherent fault trees FR-34 gives certified bounds there, not exact
values). (An earlier revision of this sentence still listed
Latin hypercube sampling, importance under uncertainty, prime implicants
and MEF event-tree/CCF import as excluded, and das9701 as the memory
boundary, after FR-28, FR-29, FR-30, FR-15 and FR-27 had brought them
into scope.) No claim in this report
extends to those. The RiskSpectrum converter (FR-19) is validated
against a hand-built table export, not against a RiskSpectrum-produced
one: the SQL extractor is a mapping skeleton with no schema filled in,
the MGL→alpha conversion follows the non-staggered NUREG/CR-5485
relations without confirmation that RiskSpectrum's MGL implementation
uses the same convention, and the Tested-model point-value fallback
reproduces RiskSpectrum's number only when the export carries `q_mean`.
Each of these is settled by the cross-check on the first real model.

The SAPHIRE importer (FR-71) is in the same position, one step further
back: its fixtures are written from the published MAR-D layouts
(NUREG/CR-6952 Vol. 7, Appendix B), no file has come out of SAPHIRE, and
nothing imported has been quantified side by side with it. Two things in
the mapping are interpretations rather than statements of the format —
that the uncertainty of calculation types 3, 5 and 7 belongs to the
failure rate, and that a gate name identifies one gate across a project —
and both are listed in `docs/saphire-import.md` as the first things to
check against a real export. The importer refuses every MAR-D file it
does not read, so what it produces is never a silently partial model, but
that is a property of the tool, not evidence about SAPHIRE.

What separates this evidence from a licensing-grade program is
organizational, not just technical, and should be stated plainly:

1. **Independence.** All V&V here was performed by the developing party.
   Since v0.1.0 most development and V&V — the v0.2.0 and v0.3.0
   features, their tests and this report's updates — has been done by an
   AI coding agent (Claude) under the maintainer's direction, committing
   directly to `main` or, for the last v0.3.0 changes, by pull request
   with CI blocking, merged on the maintainer's instruction (§2). The
   evidence is machine-checkable and regenerable, but it has had no
   independent human review.
   A qualified program requires independent review and ideally an
   independent V&V organization.
2. **Procedures.** There is no approved SQA plan, no documented review
   and approval records, no formal requirements specification preceding
   implementation (§3 was reverse-engineered from behavior), no training
   or role qualifications.
3. **Operating history.** Established codes carry years of documented
   use; this software has none.
4. **Standard conformance.** No conformance assessment against NQA-1,
   IEEE 1012, or the PRA standard's software expectations has been
   performed; this report borrows their structure, not their authority.

The repository's architecture makes closing these gaps cheaper than usual
— configuration control, regression automation, and reproducibility are
already in place — but they remain open, and the intended-use
classification of §1.1 stands until they are closed.

---

## Appendix A — Evidence regeneration

From a checkout of tag `v0.3.0`, with Python 3.9+ (CI uses 3.12; the
evidence above was produced on 3.9.6 locally and 3.12 in CI) and Rust
1.75+ (the committed lockfile is format v3, which 1.75 reads; a newer
Cargo must not be allowed to rewrite it):

```bash
pip install pyyaml jsonschema
cargo build --release --manifest-path engine/Cargo.toml
cargo test  --release --manifest-path engine/Cargo.toml        # §4.2
python ci/test_consequence_report.py                            # §4.2, FR-18
python ci/test_importance.py                                    # §4.2, FR-24
python ci/test_transfers.py                                     # §4.2, FR-11/12
python ci/test_units.py                                         # §4.2, FR-25
python ci/test_cli.py                                           # §4.2, FR-26
python ci/test_sampling.py                                      # §4.2, FR-28
python ci/test_import_mef.py                                    # §4.2, FR-15, FR-51, FR-52
python ci/test_export_mef.py                                    # §5.10, FR-14, FR-53
python ci/test_configurations.py                                # §4.2, FR-31
python ci/test_appendix.py                                      # §4.2, FR-32
python ci/test_truncation.py                                    # §4.2, FR-34, FR-39, FR-42
python ci/test_reorder.py                                       # §4.2, FR-35
python ci/test_ccf_uncertainty.py                               # §4.2, FR-36
python ci/test_importance_uncertainty.py                        # §4.2, FR-37
python ci/test_viz_diff.py                                      # §4.2, FR-40, FR-45, FR-48
python ci/canopy.py canon --check && python ci/test_canonical.py  # §4.1, FR-59
python ci/sql_projection.py guard && python ci/test_sql_projection.py  # §4.1, FR-60
python ci/test_sql_results.py                                 # §4.1, FR-61 (needs the engine)
python ci/test_migrate.py && python ci/canopy.py migrate --list  # §4.1, FR-62
python ci/canopy.py sql load && python ci/canopy.py sql check   # FR-63: the demo model, constrained and valid
python ci/test_viz_page.py --require                          # §4.1, FR-64, FR-69 (needs Playwright + Chromium)
python ci/test_relative_cutoff.py                             # FR-65 (needs the engine)
python ci/test_reference_model.py                             # FR-66 (needs the engine)
python ci/test_site.py && python ci/canopy.py site _site --revision v0.3.0  # FR-67
python ci/test_editor_support.py                              # FR-68
python ci/canopy.py expand --check                              # §4.1, FR-41
python ci/test_expand.py                                        # §4.2, FR-41
python ci/test_truncated_pipeline.py                            # §4.2, FR-42
python ci/test_house_cache.py                                   # §4.2, FR-43, FR-49
python ci/test_multi_tree.py                                    # §4.2, FR-44
python ci/test_failure_models.py                                # FR-7, FR-10, FR-17 (D-39, D-40, D-41)
# §5.5 Aralia regression (inputs: SCRAM commit b85b789, input/Aralia)
python ci/aralia_regression.py <path-to-scram>/input/Aralia
python ci/aralia_regression.py <path-to-scram>/input/Aralia --reorder --timeout 600   # FR-35 (CI)
python ci/aralia_regression.py <path-to-scram>/input/Aralia --truncated 1e-10   # FR-34 (CI)
python ci/aralia_regression.py <path-to-scram>/input/Aralia --truncated 1e-12   # FR-34 (§5.5 figures)
# §5.9 SCRAM test-suite regression (same commit; needs input/ and tests/input/)
python ci/scram_suite_regression.py <path-to-scram>              # FR-51, FR-52 (CI)
python ci/canopy.py verify                                      # all of the above + harness
python ci/test_import_saphire.py                             # §4.2, FR-71
python ci/test_import_riskspectrum.py                           # §4.2, FR-19

python ci/validate.py model schema/psa-model.schema.json       # §4.1
python ci/test_validate.py                                      # §4.1 negative tests
python ci/property_test.py --cases 60 --seed 20260708          # §5.2 (+ uncertainty stage, FR-24 checks)
python ci/property_test.py --cases 60 --seed 424242            # §5.2
python ci/property_test.py --cases 60 --seed 7                 # §5.2

# §5.11 synthetic full-scope benchmark (on demand; engine only)
python ci/benchmark_synthetic.py --sizes 1000,5000,40000 --seeds 1,2,3 --truncated 1e-8
python ci/benchmark_synthetic.py --structure random --sizes 200,1000,5000 --seeds 1,2,3 \
    --truncated 1e-8 --timeout 300 --exact-timeout 120 --report-only
# §5.7 special functions vs SciPy (on demand)
pip install scipy
python ci/crosscheck_special_functions.py

# Demo uncertainty figures quoted in docs/quantification.md
python ci/quantify.py model head.json --samples 10000 --seed 20260708

# §5.4/§5.5 need SCRAM on PATH; build recipe (incl. the boost patch)
# is scripted in .github/workflows/crosscheck.yml
python ci/crosscheck_scram.py --cases 25 --seed 20260708
python ci/crosscheck_scram.py --cases 50 --seed 99
python ci/benchmark_mef.py <path-to-scram>/input/Aralia --timeout 120

# §5.6 round trip
python ci/export_mef.py model /tmp/rt.xml --expand-ccf
python ci/import_mef.py /tmp/rt.xml /tmp/rt-model --ignore-event-trees
```

The §5.1 brute-force oracle is embedded in the property harness
(`Oracle` class in `ci/property_test.py`); the demo-model instance of it
is reconstructible in a few lines using that class against `model/`.
