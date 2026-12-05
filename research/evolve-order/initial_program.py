"""Operand-ordering heuristic for the Canopy BDD engine: the program that
OpenEvolve (or AlphaEvolve) evolves. Only the block between the EVOLVE
markers is meant to change.

Why operand order: the engine numbers basic events in the order in which
compilation discovers them (depth-first from the top gate, operands in
the order written), and AND/OR/XOR/at-least operands are folded in that
same order. Permuting the operands of a gate never changes the Boolean
function, so the result is exact whatever this function returns. Only
the size of the BDD and the time it takes to build change. The evaluator
checks that every gate gets back a permutation of its own operands, then
checks P(top) against SCRAM, so a wrong program can score badly but
cannot produce a wrong number that goes unnoticed.

Contract
--------
order_operands(tree) -> {node_id: [operand, ...]}

tree["top"]      the top node ID
tree["nodes"]    {node_id: {"op": "and"|"or"|"xor"|"atleast"|"not"|"ref",
                            "k": int (atleast only),
                            "operands": [ID, ...]}}
                 Nested sub-formulas appear as their own nodes, with IDs
                 such as "GT-G1#0".
tree["probs"]    {basic_event_id: probability}

An ID starting with "BE-" is a basic event. Any other ID is a node of
tree["nodes"], or a house event ("HE-"). Return, for any subset of the
nodes, a permutation of that node's operands. Nodes left out keep their
order. Must be deterministic: no randomness, and no dependence on dict or
set iteration order that is not fixed by the input.
"""


# EVOLVE-BLOCK-START
def order_operands(tree):
    # Baseline: keep the order as written. This reproduces the engine's
    # default `--order dfs` exactly, so the score is 1.0 by construction.
    return {}
# EVOLVE-BLOCK-END
