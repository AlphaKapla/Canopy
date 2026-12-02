# Limitations and roadmap

This is a working prototype that demonstrates the full git-native loop on a
small model. The gaps below are deliberate scope cuts, listed so nobody
discovers them the hard way. Roughly in priority order for a production
path.

## Quantification

**CCF expansion is implemented with scope limits.** Alpha-factor and
beta-factor models expand at load time (staggered and non-staggered
testing per NUREG/CR-5485); expansion is validated by a hand-computed unit
test and by the randomized property harness, whose oracle performs its own
independent expansion. Remaining limits: MGL groups are rejected with an
explicit error (convert to alpha factors), group size is capped at 8
members (combination events grow as 2^n; 8 matches common industry
practice, e.g. RiskSpectrum), and members of one group are assumed not to
appear in other groups.

**Uncertainty propagation is Monte Carlo over the model's quantities.**
Distributions are propagated through the exact BDD with state-of-knowledge
correlation ([quantification.md](quantification.md#uncertainty-propagation)),
by simple random or Latin hypercube sampling (`--sampling lhs`), over
parameters, inline quantities, event probabilities, initiator
frequencies, CCF totals and — as a Dirichlet (Beta for β) — CCF factors.
Not yet: a CCF factor distribution other than the Dirichlet with one
concentration (no per-factor spread, no correlation between a group's
total and its factors, no MGL-parameter distributions);
distributions other than lognormal/beta/gamma/uniform (normal, log-uniform,
histogram, discrete are dropped to point values by the RiskSpectrum
importer, with a warning); cut-set frequencies under uncertainty;
importance under uncertainty for end-state groups (only per risk metric)
or for events outside each metric's model-wide top K (10 in CI);
and uncertainty on the pooled cut-set table of the consequence report. Percentiles are sample percentiles with no confidence interval;
only the mean carries a standard error.

**Prime implicants: on request, and costly on large non-coherent
trees.** Minimal cut sets are listed for coherent logic;
for trees containing `not`/`xor`, `--prime-implicants` lists the prime
implicants (products of events and negated events), optionally limited
to order K by `--order-limit` ([quantification.md](quantification.md#fault-tree-output)).
The construction needs a consensus BDD per node: it completes on Aralia
cea9601 (order ≤ 3 in 12 s) but not on das9701 within minutes even at
order 2. Event-tree sequences with non-coherent failure logic get prime
implicants on request too (`ci/quantify.py --prime-implicants`); the
consequence report pools them with the cut sets (negated events shown as
¬, never counted in the minimal-cut-set FV), but the PR comment's cut-set
diff does not list them. Success
branches in event trees are handled exactly for frequencies; listed
sequence cut sets follow the delete-term convention.

**Consequence-level importance is exact but point-valued and per
expanded event.** Birnbaum, Fussell–Vesely, RAW and RRW for a metric or
end state are computed from exact BDD cofactors across every qualifying
sequence and summed across event trees
([quantification.md](quantification.md#consequence-level-importance)).
Distributions under uncertainty exist per metric, per tree and
model-wide (see the uncertainty entry for their limits). Not yet: member-
or group-level aggregates for CCF groups (combination events are ranked individually); importance
for fault-tree-level groupings (system importance). The pooled cut-set
table in `ci/consequence_report.py` remains a cut-set-based listing
(delete-term convention; overlapping cut sets can push its "coverage"
above 100%), and the minimal-cut-set Fussell–Vesely it prints beside the
exact value is the familiar approximation, kept for comparison.

**Variable ordering: two static orders and opt-in sifting, no automatic
choice.** The default orders basic events as compilation discovers them
(depth first); `--order rdfs` visits operands last-to-first; `--reorder`
sifts the order dynamically
([quantification.md](quantification.md#performance-notes)). None is a
safe default: reverse-DFS gives a smaller BDD on 25 of 42 Aralia trees
but a larger one on others (edf9203 5.5×); sifting never ends larger
(geometric mean 0.47×) but costs about seven times the time over the suite,
and on das9701 it stalls where reverse-DFS succeeds. The engine chooses
neither per tree, and the default stays the discovery order so historical
results are bit-identical. Sifting is plain Rudell sifting with CUDD's
growth bound and interaction matrix, without its lower-bound pruning,
group sifting or symmetric sifting, and it runs only at collection safe
points, so one gate whose BDD explodes between two safe points is not
helped. Nor does it reach nus9601: with `--reorder`, from either static order,
the tree is still not quantified after an hour (6.2 GB and 1.5 GB
resident at the limit); truncated bounds (FR-34) remain the only Canopy
result for it.

**Truncated quantification: coherent logic only, opt-in, bounds can be
wide.** `--truncated CUTOFF` retains exactly the minimal cut sets above
the cut-off and brackets P(top) of a fault tree, or every sequence
frequency and metric of an event tree, between rigorous bounds
([quantification.md](quantification.md#truncated-quantification-bounds));
`ci/quantify.py --truncated` carries them through the consequence report,
the appendix, the viewer and the delta report (FR-42). Not yet:
non-coherent fault trees or functional events (a model with one must be
quantified exactly, whole — there is no per-tree mix), a relative
cut-off for named configurations or within one engine process
(`quantify.py --truncated-relative`, FR-65, runs one process per tree and
no configurations; the engine alone still takes a relative cut-off for
fault trees only, FR-47), importance, uncertainty or prime implicants on the
truncated path, and any automatic choice between the exact and the
truncated method: the CI pipeline always quantifies exactly. An event-tree
sequence's interval is the difference of two truncated computations, so
it is at least as wide as both errors together. The upper bound is the
union of the retained cut sets with as many lost terms as fit a BDD of
`--upper-budget` nodes, the rest summed (FR-46): tight on the Aralia
trees the exact method also solves (relative width ≤ 1e-3 on 36 of 39 at
cut-off 1e-12, narrower still with FR-46), but on nus9601 — the tree it
exists for — even the union of its most probable lost terms does not fit
16 million nodes, so the interval at cut-off 1e-8 stays the sum bound's
[9.94e-6, 2.72e-2], and lower cut-offs do not finish within 400 s. The
budget costs memory (on Aralia's larger trees, up to about half a
gigabyte at the default) and time, and it bounds the BDD, not the
ZBDD work of choosing the split. Memory
follows the retained set and the recorded dropped terms; the ZBDD arena
is not garbage-collected (edf9204 at cut-off 1e-12: 4.6 million retained
cut sets, 8 GB, about two minutes, where the exact method takes 1.9 s).
At full scope the bounds are a few percent wide, not exact (FR-56 to
FR-58, FR-70: synthetic PSA-shaped trees of about 40,000 basic events and
21,000 gates at cut-off 1e-8, relative width about 0.045, in 50–60 s and
under 2.7 GB). What remains is almost all the error bound. The retained
union still does not fit a BDD and is bracketed by the degree-2
Bonferroni bound below and, since FR-70, the min-cut bound over blocks of
cut sets above — 0.7% apart at that size, against 2.8% with the min-cut
bound over single cut sets. Measured on the way, and not worth
building: the retained set does split into variable-disjoint components
(31 at full scope), but one holds 95% of the probability, so combining
components by independence gains nothing; and the Hunter–Worsley
spanning-tree bound is tighter than the min-cut bound at 1,000 and 5,000
events but not at 40,000, and is subsumed by the block bound. The last
0.7% needs the union itself. And
the error bound still over-counts: lost terms are multiplied through an
AND gate only by operands with at most 16 cut sets and nothing lost, a
dropped block falls back to its covering side when its pairs do not fit
the lost-term budget, and at full scope the lost terms are too many to
filter. Exact lost terms cost memory (2.7 GB against 2 GB at full
scope); `--lost-budget 0` restores the covering terms.
Random trees with the published benchmark parameters defeat both methods
from 1,000 events (V&V F-10), as they defeat the incumbent codes.

**Garbage collection is batch-oriented.** The engine collects dead BDD
nodes (mark and compact) at gate-compilation safe points once the arena
passes a threshold, and releases each compiled gate once its last
reference is consumed ([quantification.md](quantification.md#performance-notes)).
Not collected: nodes created after compilation (minimal-cut-set
extraction), and the arena is not shared across event trees or
kept between runs — a long-lived service would also need collection at
query time.

**Missing failure models.** `rate-periodic-test` covers idealized
(instantaneous, perfect) periodic-test standby unavailability; no
time-phased missions, no partial/imperfect test coverage, no
fire/seismic-specific constructs. Initiating-event `frequency` events
cannot appear inside fault trees (enforced).

**Event-tree constructs.** Transfers to event trees in the model are
followed exactly ([quantification.md](quantification.md#event-tree-output));
a transfer to a tree that is not in the model is reported and counted
nowhere, which is what the demo model's `SEQ-SLOCA-04 → ET-ATWS` does (hence
RAW = 0 for the RPS events there). `ci/export_mef.py` exports a transfer
to a tree of the model as a MEF event-tree link (FR-54), which imports
back as the same transfer (the property harness round-trips every
transfer variant without per-sequence overrides); a transfer to a tree
outside the model is exported as an ordinary sequence. The on-demand
SCRAM cross-check compares transfer expansions through such links (68
generated variants agreeing, V&V §5.4); variants with per-sequence house
overrides cannot be exported and rest on the hand-computed tests and the
property harness. Whether a target
tree's own initiator should also be quantified standalone is the
modeller's call (omit it for a transfer-only tree); the RiskSpectrum
importer keeps every initiator and warns. No Level 2 constructs (release
categories exist only as end-state strings).

**One compiler per model only on request.** The rows of an event tree
share one compiler, so each functional-event top is compiled once, and a
change of per-sequence house overrides recompiles only the gates that
reach a changed house event (FR-38, FR-43). Several event trees share one
only when quantified in one process (`ET-A,ET-B` or `quantify.py
--one-process`, FR-44), which is not the default because later trees can
differ from their standalone results in the last bits; truncated
quantification shares nothing across trees (within a tree, a gate's sets
are reused by every row whose overrides give its house events the same
values: FR-49). On the 32-row benchmark of
[quantification.md](quantification.md#performance-notes) sharing the
compiler saves 10%: the time there is in minimal cut sets and importance,
not in compiling or conjoining — the row loop's repeated conjunctions are
already served by the BDD's apply cache (a memo of them reused 125 and
saved no time: V&V F-9).

## Format and tooling

**`model.yaml` has no JSON Schema.** Every other kind of model file is
schema-validated, house events and common-cause groups since format
0.2.0 (V&V anomaly D-4). The manifest is checked by the reference linter
alone: its keys since V&V anomaly D-22, its values only partly — risk
metrics and configurations. A second copy of the manifest's rules as a
schema would have to stay in step with `validate.py`, and nothing
mechanically forces that today.

**The SQL working copy is a projection, not a database application.**
`canopy sql load | dump` (FR-60) gives tables to query and edit and
writes them back exactly, and that is all: its constraints
(FR-63) are the part of the format SQLite can state per column — the
JSON Schema's enumerations, bounds, lengths and ID patterns, and the
references held in a column — not the validator: references inside
formulas and paths, cycles, CCF membership, unit rules and the partition
are found by `canopy sql check` or after `dump`, not at the statement;
foreign keys are enforced only on connections that turn them on
(`PRAGMA foreign_keys = ON`), and house events and CCF groups, having no
schema, get only reference, boolean and JSON checks; results load
beside the model (`canopy sql results`, FR-61) only as far as
`quantify.py` writes them for event trees — no Monte Carlo draws, no
per-configuration results, no fault-tree results, cut sets only as
listed (`--mcs-limit`) — and are checked against the model by ID and end
state, not by content: after an edit they are stale until quantified and
loaded again; `model.yaml` is one JSON
document, not tables; SQLite only, one user, no server. Files generated
from templates can be read but not changed through it, and the templates
themselves are not in the database. `dump` never deletes a file, and a
new file needs a row in `files` by hand. A number typed in SQL keeps the
type SQLite gives it (`UPDATE … SET value = 48` writes the integer `48`
where the file had `24.0`; write `48.0`). Loading costs about 1.5 s per
thousand entities (the YAML reader is pure Python: 3 s for 1,900 basic
events and 1,000 gates), so a full-scope model takes about a minute;
nothing larger than that 3,000-entity model and the demo has been
projected, and no real plant model; results have been loaded for the
demo and the property harness's small models only.

**The reference model is a fixture, not a validation case, and its data
is illustrative.** `reference/` (FR-66) is a complete generic PWR, but
every number in it is an order-of-magnitude generic value that has not
been reconciled against a source document, and the plant matches no real
design; `reference/README.md` states this and lists the model's
deliberate simplifications (no branch-scoped boundary conditions, so the
loss-of-offsite-power tree duplicates 27 gates; no time phases; no
recovery actions; no dependency between human actions; Level 1 only).
There is no independent oracle for it: no published study and no second
code has quantified this plant, so it contributes evidence that the tools
handle a model of this shape, not that its results are right. It is also
not a licensing-grade example of PSA practice — a real model would carry
recovery, time-phased missions and a human-reliability analysis that
Canopy cannot express yet.

**The format version is checked by the validator, not by the engine, and
no migration has yet been needed.** `schema_version` must be the current
version for `validate.py` (FR-62); the engine does not read it, so a
model that skips validation is quantified whatever it states. `canopy
migrate` exists with its guarantees tested on chains invented for the
tests. The real chain has one step, 0.1.0 to 0.2.0, which has run on both
committed models and changed one line in each; no step has yet had to
rewrite model content. The pin that forces a new version when the format
changes covers the JSON Schema and the field lists kept in code; a rule
enforced only in the validator's code can change without tripping it.
The format grew by additions under the number 0.1.0 before it was pinned
(15 November 2026); 0.2.0 is the first version published through the
machinery. Templates are not migrated: a step that changes a
generated file is refused, and the template is updated by hand.

**Dimensional checks are a rule table, not unit algebra.** Every quantity's
unit is checked against its role by one table enforced identically in the
validator and the engine ([model-format.md](model-format.md#quantities-units-references));
units are never converted, so a model must express a rate and its time in
the same base. Not covered: the units of distribution parameters (a gamma
`scale` or uniform bounds are taken in the quantity's unit), and CCF
factors, which are dimensionless by construction (the alpha-sum check
allows a tolerance of 1e-2).

**MEF export carries distributions only where MEF and the importer
agree.** `export_mef.py --uncertainty` (FR-53) refuses CCF factor
uncertainty (MEF has no distribution for factors), distributions on
rate-repair and periodic-test inputs, and a beta, gamma or uniform whose
point value is not its mean (MEF takes the mean as the point value); a
pre-expanded export of an uncertain CCF total is valid MEF but does not
import back into Canopy. Initiating-event frequencies are never exported,
and a model with per-sequence house-event overrides is refused (they are
not written as MEF instructions).

**MEF import covers binary event trees and Canopy's distributions.**
Fault trees, alpha/beta CCF groups, private and public names, several
files, and event trees whose forks have two paths — collecting a formula
and its negation, or two split fractions summing to 1 — import, with
named branches expanded and event-tree links turned into transfers.
Lognormal, gamma, beta and uniform distributions import where Canopy
holds a distribution, and `<exponential>` events as rate-mission over a
mission time that must be given (`--mission-time`, MEF leaving it to the
analysis). Constant parameters and arithmetic are evaluated to numbers,
so those values lose their parameter structure. Refused explicitly:
forks of one or three paths, instructions (`set-house-event`, rules,
`if`, `block`), mixing collect-formula and collect-expression in one
tree, basic events without a probability, normal and histogram
distributions, a distribution inside arithmetic or as a split fraction,
mission time or CCF factor, a distribution parameter as an initiating
frequency, rates in units other than per hour, other time-dependent
models (GLM, Weibull, periodic test), substitutions, alignments, extern
functions, MGL and phi-factor groups, alpha groups that omit levels, and
components. The SCRAM dialect carries no initiating-event
frequency, so the importer uses 1 /yr and says so. A split-fraction
fork's failure path is chosen by its state name (failure, no, false,
...) or else is the second path; the choice changes no number, only
which branch Canopy calls the failure. Of SCRAM's 295 bundled inputs
outside Aralia, 54 import, all agreeing with every value SCRAM's tests
publish (including two Monte Carlo results); on the Aralia suite 42/43 trees agree with SCRAM; nus9601
exceeds memory in both engines in the test environment.

**RiskSpectrum import is verified on a hand-built export, not a real
one.** `ci/import_riskspectrum.py` reads a neutral table export
([riskspectrum-import.md](riskspectrum-import.md)); the SQL extractor that
produces it from a project database is a mapping-driven skeleton whose
table and column names must be filled in by someone with the schema, and
no real RiskSpectrum export has been through the pipeline yet. Constructs
without a Canopy equivalent are refused rather than approximated: exchange
events, boundary conditions that force a basic event, initiator fault
trees, CCF groups above 8 members or of UPM type, and MGL unless
`--mgl-to-alpha` is given (a non-staggered NUREG/CR-5485 conversion that
must be checked against RiskSpectrum's expanded CCF events, since
conventions differ between codes). A Tested reliability model with
repair-time, test-duration or first-test terms is emitted as a point value
(RiskSpectrum's `q_mean` when exported, otherwise the idealized
`rate-periodic-test`) with a warning; normal, log-uniform, histogram and
discrete distributions are dropped to point values with a warning.

**SAPHIRE import covers fault trees, and is verified on hand-built
files.** `ci/import_saphire.py` reads a MAR-D export's fault tree logic,
basic events and descriptions
([saphire-import.md](saphire-import.md)); `ci/export_saphire.py` writes
the same files back, and the round trip is a fixed point. Event trees,
sequences, end states, change sets, recovery rules, compound events and
phases are **refused**, not dropped: a SAPHIRE project is imported as its
fault trees or not at all, so a whole-model import still waits on the
event-tree side. Calculation types V, C, I, S, E, G and H and the
uncertainty types with no Canopy equivalent (normal, Dirichlet,
chi-squared, exponential, histogram, maximum entropy, seismic lognormal,
constrained non-informative, triangular) are refused for the same reason.
The fixtures are written from the published layouts (NUREG/CR-6952 Vol. 7,
Appendix B), not exported by SAPHIRE, and no imported model has been
quantified side by side with SAPHIRE; two readings of the format — the
uncertainty of calculation types 3, 5 and 7 belonging to the failure
rate, and a gate name identifying one gate across a project — are
interpretations to confirm on a real export. CAFTA import has not been
started.

**Templates cover basic events only.** `templates/` (FR-41) generates
basic events from component types; gates, CCF groups, parameters, event
trees and whole modules are written by hand — so identical trains and
multi-unit sites still repeat their logic, and parameterized sub-models
(the main cure for copy-paste in large models) remain the hardest open
format question. Types do not inherit from
each other, overrides replace a failure mode's fields whole (no partial
merge of a failure model), and `expand` reports but never deletes an
orphaned generated file.

**Viewer scale and diff scope.** Fault trees are culled to the viewport
and have a minimap (FR-64), checked on a 1,900-event, 1,000-gate tree
(10,000 node instances); event trees are culled the same way (FR-69),
checked on a generated tree of 4,096 sequences over 12 functional events
(8,204 items). Nothing larger has been opened in a browser under test.
The layout is still a plain tidy tree, unfolded: a large fault tree
is extremely wide, repeated subtrees are folded past 20,000 instances
rather than drawn once, and there is no search-and-jump to an instance.
An event tree is laid out one row per sequence, so a tree of thousands of
sequences is thousands of rows tall and the minimap is the only way
across it; sequences are neither grouped nor folded by end state, and the
minimap does not paint the branch lines. The diff mode (`--base`) marks what changed but does not draw
removed entities in the diagrams (they are listed), does not show the
named configurations' results (their definitions it diffs, FR-48), and
its diff panel is checked by hand in a browser: the browser test in CI
(`ci/test_viz_page.py`) covers drawing, selection, folding, culling, the
minimap and the presence of diff rings, not the change list or the
details panel's contents (the data they render is tested).


## Regulatory reality

The full verification and validation evidence — requirements,
traceability, anomaly log, and its own honest limitations — is organized
in [verification-validation.md](verification-validation.md).

None of the above is the actual barrier to licensing use. Regulatory-grade
PSA (NRC RG 1.200 endorsement of the ASME/ANS PRA standard, or national
equivalents) expects documented verification & validation of the *software
itself* — configuration management, a validation suite against reference
problems, documented numerical methods, and an operating history. Vendors
of established codes have spent years building that pedigree. This
repository's architecture actually helps such an effort (everything is
already under configuration control, and every result is reproducible from
a tag), but the V&V program itself is a separate, substantial undertaking.
Treat this software as suitable for research, screening, teaching, and
process demonstration — not as a licensing-basis code.
