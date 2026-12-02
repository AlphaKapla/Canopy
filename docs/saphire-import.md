# Importing a SAPHIRE model

Canopy reads the fault trees and basic events of a SAPHIRE project from
its **MAR-D** export — the ASCII interchange format SAPHIRE writes, one
file per kind of data — and writes them back out again, so a tree can
make the trip in either direction.

```bash
python ci/import_saphire.py <mard-dir | file ...> <out-model>
python ci/validate.py <out-model> schema/psa-model.schema.json
engine/target/release/canopy <out-model> FT-<TREE>

python ci/export_saphire.py <model-dir> <out-dir> [--project NAME]
python ci/test_import_saphire.py          # the tests, no SAPHIRE needed
```

## Read this first

The importer was written from the published MAR-D layouts
(NUREG/CR-6952 Vol. 7, *SAPHIRE Data Loading*, Appendix B) and is tested
against fixtures built from them and against its own round trip. **It
has not been run against an export from SAPHIRE itself**, and no
imported model has been cross-checked against SAPHIRE's own
quantification. Until both have happened, an imported model is something
to review, not evidence of agreement between the two codes — exactly the
position the RiskSpectrum importer is in
([riskspectrum-import.md](riskspectrum-import.md)).

What would close that gap, in order: one real `.FTL`/`.BEI` pair, then a
by-ID comparison of Canopy's cut sets and P(top) against SAPHIRE's for
the same trees.

## What is read

| file | holds | used for |
|---|---|---|
| `.FTL` | fault tree logic | gates, their type, their inputs, transfers |
| `.BEI` | basic event information | calculation type, probability, rate, times, uncertainty |
| `.BED` | basic event descriptions | labels |
| `.GTD` | gate descriptions | labels |
| `.FTD` | fault tree descriptions | labels |
| `.FAD` | project description | the model's ID and name |

Every other MAR-D file **stops the import**, naming itself: event tree
logic (`.ETL`, `.ETG`), sequences (`.SQL`, `.SQD`), end states, change
sets, recovery rules, compound-event libraries, phases. They are not
skipped quietly, because a project whose event trees were dropped
quantifies to something that is not the model.

## How a basic event is mapped

MAR-D's calculation type picks the Canopy failure model. The closed
forms are the same ones, so the point value is the same number:

| MAR-D | formula | Canopy |
|---|---|---|
| 1 | *p* | `probability`, `per_demand` |
| 3 | 1 − exp(−λ × mission) | `rate-mission` (λ `per_hour`, mission in `hour`) |
| 5 | λτ / (1 + λτ) | `rate-repair` (τ is the MTTR) |
| 7 | 1 − (1 − exp(−λτ)) / (λτ) | `rate-periodic-test` (τ is the test interval) |
| T | house event, failed | house event, `default: true` |
| F | house event, successful | house event, `default: false` |

Refused: `V` (value event), `C` (compound event — its plug-in is outside
the export), `I` (ignore), `S` and `E` (the min cut upper bound of
another tree), `G` and `H` (seismic screening), and the SAPHIRE 6 codes
`2`, `4`, `6`.

## How an uncertainty is mapped

MAR-D states one distribution code and one number per event, the point
value being the distribution's mean. Canopy states the distribution by
its own parameters, so each conversion is written out in the conversion
log:

| MAR-D | the number is | Canopy |
|---|---|---|
| `L` | the error factor | `lognormal`, same error factor |
| `B` | *b* of Beta(a, b) | `beta`, α = mean × b / (1 − mean), β = b |
| `G` | *a* of Gamma(a) | `gamma`, shape = a, scale = mean / a |
| `U` | the upper end point | `uniform`, lower = 2 × mean − upper |

Refused, because Canopy has no equivalent and a substitute would be a
silent change of the data: `N` normal, `D` Dirichlet, `C` chi-squared,
`E` exponential, `H` histogram, `M` maximum entropy, `S` seismic
lognormal, `O` constrained non-informative, `T` triangular.

**One interpretation to confirm.** For calculation types 3, 5 and 7 the
distribution is put on the **failure rate** — the quantity the type is
computed from and the one MAR-D's point value belongs to — not on the
derived probability. For type 1 it is on the probability. MAR-D's layout
does not state which, and this reading is the one that keeps the mean
MAR-D gives; it is the first thing to check against a real export.

## How the logic is mapped

| MAR-D gate | Canopy |
|---|---|
| `AND`, `OR` | `and`, `or` (one input: a bare reference) |
| `k/n` | `atleast`, or `and`/`or` when k = n or k = 1 |
| `NAND`, `NOR` | `not` of the `and`/`or` |
| `TRAN <tree>` | a reference to that tree's top gate |
| `CONT` | more inputs for the gate above |
| `TBL` | refused |

A fault tree's top gate is the one no other gate of that tree uses; a
tree with none, or with two, stops the import. A gate name belongs to one
tree: the same name in two trees is refused rather than merged. Transfers
to a tree outside the export are refused — Canopy would otherwise
quantify a model with a hole in it.

Names become Canopy IDs by the grammar the MEF and RiskSpectrum
importers use (upper case, `-` for anything else, a `BE-`/`GT-`/`FT-`/
`HE-` prefix, a numeric suffix if two names collide), and the original is
kept in `external_ids: {saphire: ...}`. Every entity carries a provenance
block naming the file it came from and its calculation type, and the
import writes `conversion-log.md` beside the model with every decision it
made.

## Export

`ci/export_saphire.py` writes the same six files from a Canopy model of
fault trees. It refuses what MAR-D cannot state exactly: a parameter
reference (resolve it first), a frequency model, a rate in `per_year`, a
distribution with no MAR-D code, a nested formula (give it a gate of its
own), a name over 24 characters, and any model carrying event trees or
CCF groups — a MAR-D project with only part of a model is a different
model. A reference to another tree's top gate is written back as `TRAN`.

The round trip is a fixed point after one cycle: Canopy → MAR-D → Canopy
→ MAR-D gives byte-identical files on both sides, which is what
`ci/test_import_saphire.py` asserts along with 60-odd checks of the
mapping and of every refusal.

## What is not covered

Event trees, sequences and end states; change sets and recovery rules;
compound events and their plug-ins; phases; seismic and histogram data;
the `.BEA` attribute files. Of these, event trees are the one that
matters for a whole model, and they are the next step.
