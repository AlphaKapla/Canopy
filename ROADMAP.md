# Canopy roadmap

*As of 2 September 2026. Grounded in the `Canopy` repository: `main` at `62fe89e`, tag `v0.1.0` (10 Jul 2026, 13 commits since), `docs/limitations.md`, `docs/verification-validation.md`, and the agreed priorities in `CLAUDE.md`. Milestones are sequenced by dependency, not date.*

*Revised 24 September 2026: canonical YAML writer and SQL projection added to v0.4, with the matching Studio note and open decisions. Parity with RiskSpectrum, SAPHIRE and CAFTA planned through a hybrid quantification path (v0.3), SAPHIRE and CAFTA import (v0.4), outage-schedule risk profiles (v0.7), two new milestones (v0.8 plant-grade modelling; v0.9 all hazards, all states, Level 2), an ecosystem block in v1.0, a parity map and three open decisions. Existing milestone numbers are unchanged.*

*Revised 13 October 2026: "Where the code stands" brought up to date (`main` at `e91025a`, tag `v0.2.0` of 26 Sep 2026 and 43 commits since), a status note under every milestone, and the open decisions brought up to date (templating decided). Plan text unchanged. FR-n and D-n refer to `docs/verification-validation.md`.*

*Revised 27 October 2026: v0.3 tagged; next actions updated.*

*Revised 12 November 2026: full-scope bounds narrowed (FR-58).*

*Revised 14 November 2026: SQL projection delivered (FR-60: `canopy sql load` / `dump`), on the canonical YAML writer (FR-59); RiskSpectrum model deferred.*

*Revised 15 November 2026: quantification results load into the SQL working copy (FR-61: `canopy sql results`); the format version is enforced and `canopy migrate` exists (FR-62); the SQL working copy carries the schema's constraints and `canopy sql check` runs the validator on it (FR-63); the viewer culls large fault trees to the viewport and has a minimap (FR-64); relative cut-off for event trees (FR-65). Revised 17 November 2026: model format 0.2.0 gives house events and common-cause groups a schema (D-4) and is the first version published through `canopy migrate`; the viewer culls event trees too (FR-69); the truncated bounds are narrower at full scope (FR-70); SAPHIRE fault trees import and export from MAR-D (FR-71).*

*Revised 16 November 2026: the reference model is in (FR-66): `reference/`, a whole generic PWR beside the demo fragment; the documentation site is published per tag (FR-67); editors get the schema and snippets (FR-68).*

*Revised 17 November 2026: model format 0.2.0 — house events and CCF groups are schema-defined, closing a validation hole (D-4) and giving the migration machinery its first real step.*

*Revised 5 December 2026: research track added at the end — engine heuristics found by LLM-driven evolutionary search (AlphaEvolve / OpenEvolve), starting with operand order; evaluator in `research/evolve-order/`.*

## Where the code stands (27 Oct 2026)

v0.2 and v0.3 are tagged. v0.4 and v0.5 are partly done; v0.6 onwards has not started. Per milestone:

| Milestone | Status | Done | Remaining |
|---|---|---|---|
| v0.2 Analyst's table | **Done, tagged `v0.2.0`** | Monte Carlo and Latin hypercube sampling (FR-20–23, FR-28), importance under uncertainty (FR-29, FR-37), CCF-factor uncertainty (FR-36), BDD-exact consequence importance (FR-24), transfers followed (FR-11), dimensional checks (FR-25), `canopy` CLI (FR-26), partition lint | — |
| v0.3 Engine at scale | **Done, tagged `v0.3.0`** | Garbage collection (FR-27), shared manager and selective invalidation (FR-38, 43, 44, 49), sifting (FR-35), static `rdfs` order (FR-33), prime implicants (FR-30), truncated quantification with certified bounds for fault and event trees (FR-34, 39, 42, 46, 47), one-sweep cofactors (FR-50), bounds within memory budgets (FR-56); Aralia **42/43** vs SCRAM, das9701 inside the 4 GiB cap; synthetic full-scope exit test (FR-57): truncated runs complete on ~40,000-event / ~21,000-gate PSA-shaped trees in 70–77 s and under 2 GB, exact within the bounds wherever exact completes | nus9601 (out of memory in both engines); full-scope bounds 4.5% wide (FR-58, FR-70; 37–47% at v0.3.0), almost all of it the error bound; automatic exact/truncated choice (open decision); a relative cut-off for event trees exists since 15 Nov (FR-65) |
| v0.4 Real models | **Partly done** | Component templating as authoring aid (FR-41), MEF import of event trees, CCF, expressions (FR-51) and distributions (FR-52), MEF export of distributions and transfers (FR-53, 54), SCRAM test-suite regression; RiskSpectrum converter, cross-check, SQL extractor and mapping example; canonical YAML writer (FR-59); SQL projection (FR-60) with results beside the model (FR-61); format version enforced, `canopy migrate` (FR-62); SQL constraints and `sql check` (FR-63); the reference model (FR-66) | First real RiskSpectrum model (deferred); SAPHIRE event trees and CAFTA import; a real MAR-D export to cross-check against; time-phased missions; release categories and LERF |
| v0.5 PR is the review | **Partly done** | Base-vs-head visual diff incl. parameters, CCF groups and configurations (FR-40, 45, 48); report appendix generator (FR-32); PR comment with uncertainty band and importance re-ranking (FR-37); viewport culling and minimap for fault trees, page logic browser-tested in CI (FR-64); docs and viewer on GitHub Pages per tag (FR-67); editor schemas and snippets (FR-68); the first end-to-end review of a model change on the reference model | The end-to-end review on a *model-and-engine* change; a layout that does not unfold repeated subtrees |
| v0.6 Canopy Studio | Not started | — | Whole milestone; Studio-quantification decision |
| v0.7 Living plant | Not started | Named configurations (FR-31) give the record shape | Whole milestone |
| v0.8 Plant-grade modelling | Not started | Named sensitivity cases are effectively covered by named configurations with parameter overrides (FR-31) | Rules, boundary conditions, HRA, Bayesian update, test/repair models, operating states |
| v0.9 All hazards, Level 2 | Not started | — | Whole milestone |
| v1.0 Qualified | Not started | V&V report maintained per change | Organisational work |

Next actions:

1. **SAPHIRE event trees, then CAFTA** (v0.4): the fault-tree half of the SAPHIRE path is in (FR-71); what remains is the event-tree, sequence and end-state side, and then CAFTA on the same pattern. For either, a by-ID cross-check of quantified results against the source code is what makes it evidence rather than a converter — and for SAPHIRE that needs one real MAR-D export.
2. **Automatic exact/truncated selection** (v0.3.x, an open decision): which method a tree is quantified with, and whether a model may mix them tree by tree. The bounds are now narrow enough at full scope (4.5%, FR-70) that the choice is about reporting, not accuracy.
3. **First real RiskSpectrum model** (deferred): through `ci/extract_riskspectrum_sql.py` → `ci/import_riskspectrum.py` → `ci/crosscheck_rs.py`, filling the SQL mapping from the real schema.

## At a glance

- **Now (v0.2 → v0.3)** — every number a commercial code prints, then an engine safe at plant scale and inside a long-lived process.
- **Next (v0.4 → v0.5)** — real models in without copy-paste, plus an SQL working copy that round-trips to YAML; the pull request becomes the review surface.
- **Later (v0.6 → v0.7)** — Canopy Studio and the living-plant risk monitor for the digital twin.
- **Parity (v0.8 → v0.9)** — the modelling breadth of RiskSpectrum, SAPHIRE and CAFTA: plant-grade Level 1 constructs, then fire, flood, seismic, shutdown states and Level 2. Needs only v0.2–v0.4, so it runs in parallel with Studio and the living plant; for competing with the incumbents it matters more than either.
- **Gate (v1.0)** — full-scope capability plus the organisational V&V and support that earn a licensing-grade classification.

Every milestone ends with a git tag, the V&V report updated in the same change set, the property harness and SCRAM cross-check extended to the new constructs (where SCRAM has no equivalent, as for HRA, hazards and Level 2, an independent oracle and a side-by-side run in an incumbent code take its place), and the matching `limitations.md` entries deleted.

## v0.2 — The complete analyst's table (now; builds on v0.1 only)

Goal: every result a reviewer expects from RiskSpectrum or CAFTA, on the existing O(|BDD|) probability pass, without touching the BDD core.

Uncertainty propagation first (distributions are already parsed and schema-validated): Monte Carlo over the BDD, sampling each `PAR-` once per iteration and applying it to every referencing basic event (state-of-knowledge correlation for free); mean/median/5th/95th per sequence and per metric; seeded for bit-for-bit reproducibility. Also: BDD-exact consequence-level importance (Birnbaum, FV, RAW, RRW summed frequency-weighted across sequences, replacing the cut-set approximation); event-tree transfers followed into the target tree; partition lint (Σ P = 1) on the committed model; dimensional algebra collected in one place in the validator; a single `canopy` CLI (`validate`, `quantify`, `report`, `compare`, `viz`).

Exit: percentile CDF on the demo model regenerates from tag + seed; harness checks sampled means against closed-form means; FR-19…FR-22 added with traceability; three limitations entries removed; PR comment shows ΔCDF with a 5–95% band and importance re-ranking.

**Status (13 Oct):** done and tagged `v0.2.0` on 26 Sep. Every item above is delivered, plus Latin hypercube sampling (FR-28), CCF-factor uncertainty (FR-36) and model-wide importance under uncertainty shown in the PR comment (FR-37).

## v0.3 — Engine at scale (now; prerequisite for v0.6 serve mode, v0.7 and v0.8)

Goal: clear the das9701 boundary; make the engine fit for a process that runs for days; quantify full-scope models that no exact method can hold in memory.

Garbage collection first (mark-and-compact over the node arena with index remapping), then the shared manager: each functional-event top compiled once per house configuration and reused across all sequences, removing per-sequence recompilation. Dynamic reordering (Rudell sifting, triggered on node-count growth). Prime implicants via Coudert–Madre meta-products for non-coherent cut sets. A benchmark job tracking Aralia wall time and peak node count per PR (reporting, not gating).

Hybrid quantification, the path every incumbent relies on at full scope (RSAT, FTREX, SAPHSOLVE). Exact BDD stays the default wherever it fits under the node cap; beyond it, a truncated minimal-cut-set path with absolute and relative cut-offs, quantified by an exact BDD rebuilt over the retained cut sets, which removes the rare-event and min-cut-upper-bound overcount that matters for high-probability events such as seismic failures. Every reported figure carries its method, cut-off and a truncation-error estimate, and the PR comment flags any change that moves a result from exact to truncated. Sequences quantified in parallel.

Exit: das9701 quantified under the memory cap and agreeing with SCRAM (42/43); harness asserts GC on/off identity and prime-implicant set equality against a brute-force oracle; an engine-only PR reports "quantitatively neutral" across the demo model and all 43 Aralia trees; hybrid mode completes on synthetic full-scope-sized models (at least 10,000 basic events and 20,000 gates, generated like the trees in published engine benchmarks such as the 2024 INL / NC State SAPHSOLVE–FTREX–XFTA–SCRAM study), and on every tree where exact BDD also completes, the gap to the exact result stays within the reported truncation-error estimate.

**Status (27 Oct):** done and tagged `v0.3.0` on 27 Oct. Delivered: garbage collection (FR-27), shared manager with selective invalidation and cross-tree sharing (FR-38, 43, 44, 49), sifting (FR-35, opt-in, arena geo-mean 0.47x on Aralia), prime implicants (FR-30), truncated quantification with certified bounds (FR-34, 39, 42, 46, 47), one-sweep cofactors (FR-50), bounds within memory budgets (FR-56: Bonferroni and partial-union lower bounds, min-cut upper bound). das9701 agrees with SCRAM inside the 4 GiB cap (**42/43**). Synthetic exit test (FR-57, V&V §5.11): on PSA-shaped trees of 1,000 / 5,000 / ~40,000 basic events (~21,000 gates at full scope), 9 of 9 truncated runs complete — full scope in 70–77 s and under 2 GB — and the exact P(top) lies within the bounds in every model where the exact BDD completes (it fails from 5,000 events). Random trees with the published benchmark parameters defeat both methods from 1,000 events, as they do the incumbents (V&V F-10). Since the tag, FR-58 narrowed the full-scope bounds from 37–47% to 6–8% relative width, and FR-70 (the min-cut bound over blocks of retained cut sets) to 4.5%, of which the error bound is 3.8%. Open: nus9601; the last few percent of the full-scope bounds (Bonferroni against min-cut on the retained union); automatic exact/truncated selection (the relative cut-off for event trees was added on 15 Nov, FR-65: `quantify.py --truncated-relative R`).

## v0.4 — Real models in, real models out (next; independent of the engine milestones)

Goal: a plant-scale model — thousands of basic events, identical trains, several units — can be authored in Canopy or brought in from an existing tool without copy-paste.

Component templating: a `templates:` mapping of parameterised sub-models instantiated with an ID prefix and parameter bindings, expanded deterministically by the loader, plus `canopy expand` to emit the flat model for review; expansion joins the property harness (expanded train ≡ hand-written train). MEF import extended to event trees, CCF groups, parameter expressions (full round trip). The RiskSpectrum import path (converter, cross-check and extractor skeleton exist; the first real export and its cross-check are what remain). SAPHIRE (through its MAR-D text export) and CAFTA (fault-tree and basic-event files) import on the same pattern, each with a by-ID cross-check of quantified results against the source code, so a model from any of the three incumbents enters Canopy with evidence that nothing changed in transit. Time-phased missions and imperfect test coverage. Release categories as first-class end states, LERF as a manifest metric. A `canopy migrate` tool giving the existing `schema_version` field teeth (a published migration for every step).

Canonical YAML writer and SQL projection. Git remains the only source of truth; SQL (Structured Query Language) is a derived, editable working copy of one commit, never a second master. First a canonical serialiser (fixed key order, quoting and number formatting) such that `dump(load(yaml))` is byte-identical for every committed model; it becomes the single write path for `canopy migrate`, `canopy expand`, the RiskSpectrum importer and, later, Studio. On top of it, `canopy sql load` projects a commit into an SQLite database (tables keyed by the existing immutable IDs, table definitions generated from `psa-model.schema.json` so the two cannot drift, foreign keys and `CHECK` constraints mirroring the reference linter and unit rules), and `canopy sql dump` writes it back as canonical YAML, so bulk edits and ad-hoc queries made in SQL return as an ordinary git diff and PR, with the full validator and risk-delta comment unchanged. The database is never committed: it lives under a git-ignored `.canopy/cache/<commit>/`, keyed by commit hash and rebuilt in seconds (even a full-scope model is tens of megabytes of YAML). Quantification results for that commit (minimal cut sets, sequence frequencies, importance tables) load into the same cache for RiskSpectrum-style querying, which is where SQL pays off most. The same projection serves as the staging area for the RiskSpectrum import (extractor → SQL → canonical YAML). How it treats templates and whether shared servers are supported are open decisions below.

Exit: a public reference model well beyond the fragment validates, quantifies, round-trips through MEF and becomes the second regression fixture; SCRAM's bundled event-tree examples import and cross-check; a per-system `CODEOWNERS` example ships with it; the property harness asserts YAML → SQL → YAML byte identity and identical quantification from YAML-loaded and SQL-loaded models, on the demo, the reference model and randomly generated models; an SQL-side bulk edit on the reference model reaches a merged PR through `canopy sql dump`; CI fails if a database file is ever committed; at least one SAPHIRE and one CAFTA model import and match their source code's results by ID (privately where the model cannot be redistributed).

**Status (15 Nov):** partly done. Delivered: templating as an authoring aid that expands into committed, reviewable files (FR-41); MEF import of event trees, CCF groups, constant expressions and links (FR-51) and of distributions (FR-52); MEF export of distributions and transfers (FR-53, 54), round-tripped by the harness; SCRAM's bundled examples import and agree with its published values; RiskSpectrum converter, cross-check and SQL extractor with a mapping example. Since then: the canonical YAML writer (FR-59: `canopy canon`, the demo model rewritten in canonical form and checked by CI, `canopy expand` and both importers writing through it). And the SQL projection (FR-60: `canopy sql load | dump | path`, an SQLite working copy under the git-ignored `.canopy/cache/<commit>/`, tables generated from the JSON Schema, exact both ways — the property harness asserts YAML → SQL → YAML byte identity on every generated model and the tests on the demo model; CI fails if a database is committed). Decided on the way: files generated from templates are readable in SQL but changed only through their template; SQLite only, no shared server. Quantification results load beside the model (FR-61: `canopy sql results`, tables `r_*` for sequences, metrics, cut sets, importance and uncertainty summaries, joinable to the model's tables; the consequence report's cut-set and importance tables are reproduced by two queries in the tests). The tables carry the JSON Schema's rules as SQLite constraints and `canopy sql check` runs the validator on the model in the database (FR-63); the reference linter and unit rules are reached through that command, not mirrored rule by rule as SQL constraints, which SQLite cannot state. Of the SQL exit criteria, still open: the same checks on the reference model and a bulk edit on it reaching a merged PR (they wait for that model). The format version has teeth (FR-62): the validator reads only the current `schema_version`, the format is pinned so that CI fails when it changes without a new version and its migration, and `canopy migrate` applies the published steps through the canonical writer, validating before it writes; with one version so far, no step exists and none has run on a real model. And the reference model (FR-66): `reference/`, a complete generic PWR Level 1 internal-events model (7 initiating events, 8 event trees, 24 fault trees, 115 basic events, 11 common-cause groups, 2 metrics, 5 configurations) that validates, quantifies exactly, round-trips through MEF to 1e-12 and through the SQL working copy byte for byte, with its invariants checked in CI and no expected number stored. Remaining of the SQL and review exit criteria: an SQL-side bulk edit on it reaching a merged PR, and the v0.5 end-to-end review. SAPHIRE fault trees and basic events import from MAR-D and export back to it (FR-71), the round trip a fixed point; its event trees, and CAFTA, are not started, and neither is verified against a real export yet. Not started: time-phased missions, release categories and LERF. The first real RiskSpectrum model is deferred.

## v0.5 — The pull request is the review (next; builds on v0.2 and v0.4)

Goal: a reviewer can approve or reject a model change from the PR alone.

Viewer base-vs-head visual diff, viewport culling and minimap; viewer and docs deployed to GitHub Pages per tag; PR comment links into the diff view and carries the uncertainty band and importance re-ranking; a documentation generator assembling report appendices (basic-event, CCF, sequence tables) from provenance blocks as derived artifacts; JSON Schema published for the VS Code YAML extension plus snippets.

Exit: a model-only PR on the reference model reviewable end to end from the comment and hosted diff viewer; docs and viewer live at a tag URL; generated appendices match the committed model on every CI run.

**Status (15 Nov):** partly done. Delivered: visual diff (FR-40) extended to parameters, CCF groups (FR-45) and named configurations (FR-48), CI artifact on PRs; appendix generator (FR-32); PR comment with uncertainty band and importance re-ranking (FR-37). Since then: fault trees are culled to the viewport with a level of detail and a minimap, and the page's logic runs in headless Chromium in CI (FR-64; a 1,900-event tree holds under 200 elements in the page instead of 66,000). Since then: the documentation site (FR-67), built by `canopy site` and deployed to GitHub Pages on every `v*` tag — every document rendered with its links rewritten, the revision on every page, and the viewer for each model built from that revision's own quantification; the risk-delta comment now links to the run's artifact, which is where the diff viewer lives. Since then: editor support (FR-68: a schema entry point per file kind, globs and 14 snippets, with `ci/test_editor_support.py` expanding every snippet and validating it), and the first end-to-end review of a model change on the reference model (PR #18: an SQL-side edit, dumped back through `canopy sql dump`, reviewed from the risk-delta comment, which showed point values unchanged and the uncertainty band moving). Since then: event trees are culled the same way (FR-69), laid out whole and drawn from the viewport, checked on a generated tree of 4,096 sequences (552 elements in the page for 8,204 items). The schema for house events and CCF groups is done, as model format 0.2.0: both kinds are schema-defined, an unknown field in either is an error where 0.1.0 ignored it (D-4), the hand-declared field orders are gone from `ci/canonical.py` (D-45), and the change went out through FR-62's machinery with `canopy migrate --write` moving both committed models. **Pages must be switched to "GitHub Actions" once in the repository settings before the deploy job can succeed.**

## v0.6 — Canopy Studio (later; builds on v0.3 if served, and v0.5)

Goal: an analyst who never opens a terminal can change a failure rate with a justification, see the risk impact, and submit it for review.

The interface and branding already designed become software: a browser app over git — pick a branch, edit entities through forms that make provenance impossible to skip, live validation, quantify, open the PR. The CI pipeline and v0.5 review flow stay unchanged. Flat sequence table remains the source; the staircase becomes an editable rendering. Architectural fork: WebAssembly build of the engine in the browser (no server, offline) versus `canopy serve` (central, needs v0.3 GC). Either way, Studio can edit a per-branch v0.4 SQL projection and write back only through the canonical YAML writer.

Exit: end to end without a terminal (open Studio → change a rate with justification → PR → CI posts ΔCDF → merge); Studio never writes a derived artifact into the repo.

**Status (13 Oct):** not started.

## v0.7 — The living plant (later; builds on v0.3 and v0.6)

Goal: the reactor digital-twin dashboard reports instantaneous risk for the plant's actual configuration, reproducibly.

Keep house events as BDD variables and restrict at query time instead of folding them at compile time (harness asserts restrict ≡ fold for random configurations); time-dependent unavailability evaluated at a moment t; configuration risk metrics (instantaneous CDF, ICCDP over a window, allowed-outage-time signalling) served to the dashboard, plus risk profiles over a planned outage or maintenance schedule, as RiskWatcher and EOOS provide (a schedule is an ordered list of configuration records); the manifest already defines named configurations as house-event override sets, so a live configuration is a small record of the same shape and every displayed snapshot regenerates from model tag + record.

Exit: dashboard shows CDF for a live configuration with sub-second reconfiguration on the reference model; any displayed figure regenerates from tag + configuration record with the batch CLI.

**Status (13 Oct):** not started. Named configurations (FR-31) already define the configuration-record shape this milestone relies on.

## v0.8 — Plant-grade modelling (parity; builds on v0.2, v0.3 and v0.4)

Goal: every construct a full-scope Level 1 PSA relies on, so a RiskSpectrum, SAPHIRE or CAFTA model imports without losing meaning, and a new one can be built in Canopy without workarounds.

Structured rules, never scripts: mutually exclusive events and recovery rules as a `rules:` mapping carrying provenance like any basic event, applied as Boolean constraints on the exact path and as cut-set post-processing on the truncated path, with the harness asserting both give the same answer. Event-tree boundary conditions and exchange events (house-event and basic-event substitutions scoped to a branch or sequence), covering RiskSpectrum boundary conditions and SAPHIRE flag sets. Human reliability: human failure events record their method (SPAR-H computed natively; THERP and EPRI HRA Calculator results carried as sourced values), and dependency between human failure events appearing together in a cut set or sequence is assessed with THERP dependency levels and a joint-probability floor. Reliability data: a `data:` entity holding a generic prior and plant evidence, Bayesian-updated (gamma–Poisson and beta–binomial first) into the `PAR-` it feeds, with prior source and evidence window as provenance. The remaining time-related unavailability models (repairable, standby with test and repair downtime), the equivalent of RiskSpectrum's I&AB add-on. Plant operating states: low-power and shutdown states as first-class configurations with time fractions, aggregated to annual CDF. Named sensitivity cases (parameter and house-event override sets in the manifest) quantified by CI next to the base case.

Exit: a full-scope-sized Level 1 internal-events model (the v0.4 reference model extended, or an imported one) using every construct above quantifies with uncertainty; an imported model with recovery rules and boundary conditions matches its source code within the truncation-error estimate; the harness asserts constraint path ≡ post-processing path and checks posterior means against closed form; HRA dependency and Bayesian update each get an independent-oracle validation leg.

**Status (13 Oct):** not started. Named configurations with parameter overrides (FR-31) already cover named sensitivity cases quantified next to the base case.

## v0.9 — All hazards, all states, Level 2 (parity; builds on v0.8)

Goal: one model carries internal events, internal fire and flood, seismic, all operating states and Level 2, as a full-scope PSA for an SMR or large-plant licence application does.

Hazard mapping: a structured mapping of hazard scenarios (fire compartments and scenarios, flood areas) onto the existing basic events and initiating events, in the spirit of EPRI's FRANX, expanded deterministically by the loader like templates, so the internal-events logic stays the single source; ignition frequencies, severity factors and non-suppression probabilities are parameters with provenance. Seismic: the hazard curve discretised into bins, each bin an initiating event; component fragilities (median capacity, βr, βu) as a basic-event model; fully correlated failures for identical components in the same location. Exact BDD matters here more than anywhere, because high failure probabilities break rare-event cut-set arithmetic (the reason incumbents bring in BDD codes such as ACUBE for seismic), so this is Canopy's natural advantage. Other external hazards (high winds, external flooding) through the same mapping. Multi-unit sites: shared systems and site-level metrics. Level 2: plant damage states binned from Level 1 end states, containment event trees with their own functional events and phenomenological basic events, release categories, LERF and LRF.

Exit: a combined internal-events, fire, seismic and Level 2 model quantifies end to end in CI; seismic bin results match closed-form fragility convolution; one published worked example per hazard is reproduced; at least one hazard model is quantified side by side in an incumbent code, with every difference explained.

**Status (13 Oct):** not started.

## v1.0 — Qualified (gate; builds on v0.4, v0.7 and v0.9; mostly organisational)

Goal: move the intended-use classification from "research, screening, teaching" to a defensible basis for safety-decision use, on a format that will not break under its users.

V&V §9 is the checklist: written SQA plan; requirements specification maintained ahead of implementation; independent review of the V&V evidence; conformance mapping against IEEE 1012 and the software expectations behind the ASME/ANS PRA standard as endorsed by RG 1.200, with the French frame alongside; release procedure with signed tags and an automated reproducibility check; operating history via published case studies. Schema 1.0 with a compatibility guarantee and migrations. Contributing guide, named maintainers, security policy, release cadence, signed binaries on three platforms. The ecosystem incumbents' users take for granted: a user manual and a theory manual, a training course built on the reference model, a support policy with response times, a long-term-support branch for any tag used in a licensing submission, and a published side-by-side benchmark against RSAT, SAPHSOLVE or FTREX on a shared model. Operating history includes at least one external pilot user (an SMR developer, a technical support organisation or a university).

Exit: an independent reviewer signs off the V&V report for the 1.0 tag and §1.1 is updated to match; every `limitations.md` entry is closed or explicitly carried into 1.x with a reason; the side-by-side benchmark and at least one external pilot are published.

**Status (13 Oct):** not started beyond the V&V report, which is updated in the same change set as each requirement.

## Parity map

What an analyst gets from RiskSpectrum, SAPHIRE or CAFTA today, and where Canopy closes the gap.

| Capability | Canopy milestone |
|---|---|
| Uncertainty propagation, consequence-level importance | v0.2 |
| Full-scope quantification (truncated cut sets, exact BDD over the retained set) | v0.3 |
| Import from RiskSpectrum, SAPHIRE and CAFTA; model building from templates | v0.4 |
| Cut-set browsing and querying | v0.4 (SQL results cache), v0.5 (viewer) |
| Report appendices generated from the model | v0.5 |
| Graphical editing | v0.6 |
| Configuration risk monitoring and outage planning | v0.7 |
| Recovery rules, mutually exclusive events, boundary conditions, exchange events | v0.8 |
| HRA quantification and dependency; Bayesian data update; test and repair unavailability | v0.8 |
| Low-power and shutdown states; sensitivity cases | v0.8 |
| Internal fire and flood, seismic, other external hazards, multi-unit | v0.9 |
| Level 2 (release categories and LERF, then containment event trees) | v0.4, v0.9 |
| Regulatory track record, manuals, training, support | v1.0 |

Canopy's own lead, which none of the three offers, is kept at every step: git review, a CI risk delta on every change, mandatory provenance, exact results wherever they fit, and bit-for-bit reproducibility from a tag.

## Dependency map

```mermaid
graph LR
  v01["v0.1 the loop closes"] --> v02["v0.2 analyst's table"]
  v01 --> v03["v0.3 engine at scale"]
  v01 --> v04["v0.4 real models"]
  v02 --> v05["v0.5 PR is the review"]
  v04 --> v05
  v03 --> v06["v0.6 Canopy Studio"]
  v05 --> v06
  v03 --> v07["v0.7 living plant"]
  v06 --> v07
  v02 --> v08["v0.8 plant-grade modelling"]
  v03 --> v08
  v04 --> v08
  v08 --> v09["v0.9 all hazards, Level 2"]
  v04 --> v10["v1.0 qualified"]
  v09 --> v10
  v07 --> v10
```

v0.2, v0.3 and v0.4 are mutually independent; the order above is the order of value to an analyst. The two later branches, v0.6–v0.7 (Studio, living plant) and v0.8–v0.9 (parity), do not depend on each other; parity is the one that decides whether Canopy can carry a full-scope PSA.

## Open decisions

| Decision | Options | Needed by |
|---|---|---|
| Where Studio quantifies | WebAssembly engine in the browser (offline, local results) vs `canopy serve` API (central, multi-user, needs v0.3 GC) | before v0.6 |
| RiskSpectrum import route | **Decided 2 Sep 2026:** neutral table export (CSV/JSON) fed by a mapping-driven SQL extractor or the RiskSpectrum PSA Macro; converter + by-id cross-check landed as `ci/import_riskspectrum.py` / `ci/crosscheck_rs.py` (V&V FR-19). Remaining: fill the SQL mapping from the real schema and run the first real model. | done |
| Templating semantics | **Decided:** YAML-level templates that expand into committed, literally reviewed model files; the engine never reads templates (FR-41, option D). Remaining: templates for gates/modules and CCF groups. | done |
| MGL CCF groups | keep rejected (small CCF surface, clean SCRAM comparison) vs support for imports. *Today:* still refused by the MEF importer, along with phi groups. | can stay open |
| Depth of Level 2 at v0.4 | release categories + LERF as manifest metrics only, with containment event trees deferred to v0.9 (parity needs them eventually) vs containment event trees from the start | before v0.4 |
| SQL projection under templating | **Decided 14 Nov 2026 (FR-60):** the database holds the expanded model; generated files are readable there and `dump` refuses to change them (the template is edited and expanded, as for a hand edit), so nothing needs restoring. Template sources are not in the database. | done |
| Method selection | exact BDD with automatic fallback to truncated cut sets vs method fixed per analysis case by the analyst. *Today:* the analyst chooses (`--truncated`); exact is never replaced automatically (FR-34). | before tagging v0.3 with the hybrid exit |
| Rule semantics | Boolean constraints in the BDD as the reference (exact, order-independent), with cut-set post-processing as the import-faithful approximation, vs post-processing as the reference (matches incumbents' numbers) | before v0.8 |
| Hazard representation | scenario-to-basic-event mapping tables (FRANX-style) vs hazard fault-tree fragments generated by templates | before v0.9 |
| SQL targets | SQLite only (single file, no server, per-commit cache) vs also SQL Server / PostgreSQL as a shared service outside the repo, one schema per branch or tag. *Today:* SQLite only (FR-60). | can stay open (SQLite first) |

## Research track — evolved engine heuristics (after v1.0, or alongside; depends on nothing)

Goal: find better engine heuristics by LLM-driven evolutionary search (AlphaEvolve, Google DeepMind 2025; OpenEvolve, its open-source counterpart), without ever letting a search result into a verified path unreviewed.

The method: a program is mutated by an LLM, every mutant is scored by an automatic evaluator, and the best survive to the next round. It only applies where the evaluator can (a) prove correctness mechanically and (b) measure quality objectively. In Canopy that rules out the cut-set minimisation, the probability pass and the bounds, where a subtly wrong optimisation that passes tests would be a safety defect. It rules in the heuristics whose output cannot change a result, only its cost:

1. **Operand / variable order** (started): permuting a gate's operands keeps its function, and the engine's default order follows operand order, so any candidate is exact by construction. Scored on BDD node count over 22 Aralia trees, with 19 more held out; gated on permutation checks and P(top) against SCRAM and against `dfs`. First measurements: an 8-line hand heuristic already scores 1.15 (train) / 1.32 (holdout) against `dfs`, while tripling a few trees — the trade-off the search is for.
2. **Fold order inside a gate**: which operands to combine first (today `Compiler::fold` combines them one after another, in written order), apart from the variable order they induce.
3. **Sifting policy** (FR-35): when to trigger, which variables to sift first, when to stop — the "automatic choice" left open under v0.3.
4. **Truncation exploration order**: which gates to expand first so that the cut-off prunes early, scored on time and bound width at a fixed cut-off (FR-34 invariants unchanged).
5. **Exact/truncated selection** (open decision): a learnt predictor of whether exact BDD will fit, scored on Aralia and the synthetic full-scope trees.

Rules: everything lives in `research/`, outside `engine/` and `ci/`, and outside the V&V report; nothing there is used by a reported result. A promising heuristic is read, simplified by hand and re-implemented in `engine/` as an opt-in option (like `--order rdfs`), with the full verification of any engine change: unit tests, property harness, Aralia in CI, an FR in V&V §3 with evidence and traceability, and the `limitations.md` entry. Generalisation is checked on the holdout trees, das9701, the synthetic full-scope trees and the reference model before anything moves.

Exit: one evolved heuristic adopted as an engine option, beating both `dfs` and `rdfs` on the geometric mean of Aralia node counts with no tree worse than a stated factor, and the experiment reproducible from `research/` at the tag.

**Status (5 Dec):** evaluator and baseline in `research/evolve-order/` (README there); no evolution run yet.

*The Studio and living-plant milestones draw on the interface design and digital-twin dashboard described outside the repository; they were not inspected. The parity milestones are scoped from public descriptions of RiskSpectrum, SAPHIRE and CAFTA rather than their manuals; details should be checked against hands-on use of each code.*
