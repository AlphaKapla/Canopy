# Evolving the engine's operand order (research, not a validated tool)

An experiment in using LLM-driven evolutionary search (AlphaEvolve and its
open-source counterpart [OpenEvolve](https://github.com/codelion/openevolve))
to find a better static variable order for the BDD engine. Nothing in this
directory is used by the engine, by `ci/`, or by any result Canopy reports.
It is not covered by `docs/verification-validation.md`. If a heuristic found
here turns out to be worth keeping, it gets implemented in `engine/` and
verified like any other engine change (see the roadmap, *Research track*).

## Why this target

Variable order decides the BDD's size, sometimes exponentially (V&V §5.5:
`--order rdfs` and `--reorder` exist because of it). Two things make order
a safe target for search:

- **The answer stays exact.** The engine numbers basic events in the order
  compilation discovers them (depth-first, operands in the order written)
  and folds AND/OR operands in that same order. Permuting a gate's
  operands never changes its Boolean function. A candidate can therefore
  only make the BDD larger or smaller, never the result wrong.
- **The score is cheap and objective.** `bdd_nodes` is printed by the engine,
  is deterministic and does not depend on the machine.

The evolved program changes **no engine code**. It permutes gate operands
in the model, and the unchanged engine compiles the result.

## What the evaluator checks

`evaluator.py` runs the candidate on every tree in the set. Any one of the
following failures gives the candidate a score of 0:

1. **Function preserved:** every list the candidate returns is a permutation
   of that node's own operands.
2. **Engine completes** every tree within the timeout (60 s) and memory cap
   (4 GiB).
3. **Result unchanged:** P(top) agrees with SCRAM's committed reference
   (`ci/fixtures/aralia-scram-reference.json`, its tolerance) **and** with
   Canopy's own default-order result to 1e-9 relative. A failure here
   cannot come from a bad candidate (a permutation keeps the function).
   It would be an engine defect, so the message says to log it in V&V §7.

If all pass, `combined_score = 1 / geometric mean of nodes(candidate) /
nodes(dfs)`, so the baseline scores 1.0. The worst tree's ratio and the
counts of smaller and larger trees are reported beside it.

Candidates are untrusted, generated code. Each one runs in its own
isolated interpreter (`python -I`) with a timeout, and sees only the tree.

**Train/holdout split.** Evolution sees 22 Aralia trees. Another 19, from
the same families, are held out to check that a heuristic generalises. das9701
and nus9601 are excluded from both sets because they are too slow to be
scored thousands of times.

## Run it

```bash
cargo build --release --manifest-path engine/Cargo.toml
pip install pyyaml
# Aralia trees from SCRAM (same commit as the committed reference):
git clone --filter=blob:none --no-checkout https://github.com/rakhimov/scram /tmp/scram
git -C /tmp/scram sparse-checkout set input/Aralia
git -C /tmp/scram checkout b85b78940de38996eeffec54d946824bd4280a1c

cd research/evolve-order
python evaluator.py prepare /tmp/scram/input/Aralia     # ~20 s: import + baseline
python evaluator.py score initial_program.py --set all  # baseline: 1.0
python evaluator.py score my_heuristic.py --set holdout --table

# Evolution (pip install openevolve; API key in the environment):
openevolve-run initial_program.py evaluator.py --config config.yaml
```

## First measurements (5 Dec 2026, laptop-class cloud VM)

| candidate | train score | holdout score | worst tree |
|---|---|---|---|
| `initial_program.py` (as written = `dfs`) | 1.000 | 1.000 | — |
| every operand list reversed | 0.99 (all 41 trees together) | — | isp9604 ×3.2 |
| operands by ascending support size (8 lines) | 1.15 | 1.32 | edfpa14p ×3.4 |

The spread per tree is wide. Reversal alone makes edf9206 19 times smaller
(455,203 → 24,154 nodes) and isp9604 3 times larger. The 8-line hand
heuristic already beats the default on average, but it triples some trees.
This is the kind of trade-off evolution can explore. It also means the
score needs care: a geometric mean alone rewards a heuristic that wins
often and loses badly on one tree. If that happens, add a penalty for the
worst ratio before trusting the winner.

One full evaluation over the training set takes about 20 s, so a
200-iteration run takes about an hour of compute plus the LLM calls.

## If something promising comes out

1. Score it on `--set holdout`. A heuristic that only wins on the training
   set has learnt those trees, not something general.
2. Run it on das9701, the synthetic full-scope trees
   (`ci/generate_fault_tree.py --structure psa`) and the reference model.
3. Read it. Evolved code can be convoluted. Keep the idea, not the code.
4. Implement it in `engine/` as a new `--order` value (opt-in at first,
   like `rdfs`), with the full verification: cargo tests, property harness,
   Aralia in CI, an FR in V&V §3 with evidence and traceability, and a
   `docs/limitations.md` update.
