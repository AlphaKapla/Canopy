//! canopy: quantify fault trees and event trees from a git-native PSA
//! YAML model.
//!
//! Usage:
//!   canopy <model-dir> <FT-ID|ET-ID> [--house HE-ID=true ...]
//!           [--mcs-limit N] [--prob-only] [--json]
//!           [--samples N [--seed S] [--keep-samples]]
//!
//! `--samples N` adds a Monte Carlo propagation of the model's
//! state-of-knowledge uncertainty (docs/quantification.md): N iterations of
//! the exact BDD probability pass with every uncertain quantity sampled once
//! per iteration from a random number keyed by (seed, quantity ID,
//! iteration). Point results are computed and printed exactly as without
//! the flag.

mod bdd;
mod model;
mod reorder;
mod uncertainty;
mod zbdd;

use anyhow::{anyhow, bail, Result};
use bdd::{Bdd, ProbPlan};
use model::{EventTreeDef, Formula, FormulaOp, Model, Outcome, Sampler};
use uncertainty::{Sampling, Summary};
use serde_json::json;
use std::collections::HashMap;
use std::path::PathBuf;

struct Compiler<'m> {
    model: &'m Model,
    bdd: Bdd,
    var_of_be: HashMap<String, u32>,
    be_of_var: Vec<String>,
    gate_cache: HashMap<String, u32>,
    in_progress: Vec<String>,
    coherent: bool,
    /// House-event values overriding the model's (per-sequence overrides,
    /// accumulated along a transfer chain). A gate compiled under one set
    /// of values is reused under another only if none of the house events
    /// it reaches changed value (see `set_house`).
    house: HashMap<String, bool>,
    /// Memo of `gate_house_deps`: the house events each gate reaches.
    house_deps: HashMap<String, Vec<String>>,
    /// Gates compiled, and cached gates dropped / kept by house-value
    /// changes (reported on stderr with --gc-stats).
    pub gates_compiled: usize,
    pub house_dropped: usize,
    pub house_kept: usize,
    /// Handles held across a possible garbage collection (partial results
    /// of the formula being compiled, the caller's accumulators): GC roots,
    /// remapped in place. See `maybe_gc`.
    pinned: Vec<u32>,
    /// Collect when the arena exceeds this many nodes (then the threshold
    /// becomes max(initial, 2 × survivors)); `usize::MAX` disables GC.
    gc_threshold: usize,
    gc_initial: usize,
    /// Collections performed (reported on stderr with --gc-stats).
    pub gc_runs: usize,
    /// References to each gate not yet consumed (see `plan_uses`): when a
    /// gate's count reaches zero its cache entry is dropped, so its BDD
    /// becomes garbage unless something else holds it. Gates without a
    /// count stay cached (never wrong, only less memory-efficient).
    uses_left: HashMap<String, usize>,
    /// Dynamic reordering (`--reorder`): sift the variable order at a safe
    /// point once the live BDD exceeds `reorder_threshold` nodes (then
    /// twice the sifted size, or every safe point when the initial
    /// threshold is 0). None: the order is never changed.
    reorder: Option<ReorderState>,
}

struct ReorderState {
    threshold: usize,
    initial: usize,
    limits: reorder::SiftLimits,
    runs: usize,
    /// (live nodes before, after) of the last reordering.
    last: (usize, usize),
}

/// Default live-node count that triggers the first reordering with
/// `--reorder` (later ones at twice the size the previous one left).
const DEFAULT_REORDER_THRESHOLD: usize = 1 << 16;

/// Default garbage-collection threshold (nodes): small models never
/// collect; large ones collect before the arena and its tables dominate
/// memory. `--gc-threshold N` overrides it (tests force N = 1).
const DEFAULT_GC_THRESHOLD: usize = 1 << 22;

impl<'m> Compiler<'m> {
    fn new(model: &'m Model) -> Self {
        Compiler {
            model,
            bdd: Bdd::new(),
            var_of_be: HashMap::new(),
            be_of_var: Vec::new(),
            gate_cache: HashMap::new(),
            in_progress: Vec::new(),
            coherent: true,
            house: HashMap::new(),
            house_deps: HashMap::new(),
            gates_compiled: 0,
            house_dropped: 0,
            house_kept: 0,
            pinned: Vec::new(),
            gc_threshold: DEFAULT_GC_THRESHOLD,
            gc_initial: DEFAULT_GC_THRESHOLD,
            gc_runs: 0,
            uses_left: HashMap::new(),
            reorder: None,
        }
    }

    /// Count the references each gate will receive when `tops` are
    /// compiled once each: one per top, plus one per occurrence in the
    /// formula of every gate reachable from them (each formula is compiled
    /// once). Enables early release of cached gate BDDs; an undercount can
    /// only cause recompilation, never a wrong result.
    fn plan_uses(&mut self, tops: &[&str]) {
        fn refs<'f>(f: &'f Formula, out: &mut Vec<&'f str>) {
            match f {
                Formula::Ref(id) => out.push(id),
                Formula::Op(op) => match op {
                    FormulaOp::And(xs) | FormulaOp::Or(xs) | FormulaOp::Xor(xs) =>
                        xs.iter().for_each(|x| refs(x, out)),
                    FormulaOp::Not(x) => refs(x, out),
                    FormulaOp::Atleast { of, .. } => of.iter().for_each(|x| refs(x, out)),
                },
            }
        }
        let mut uses: HashMap<String, usize> = HashMap::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut stack: Vec<String> = Vec::new();
        for t in tops {
            *uses.entry(t.to_string()).or_default() += 1;
            stack.push(t.to_string());
        }
        while let Some(g) = stack.pop() {
            if !g.starts_with("GT-") || !seen.insert(g.clone()) {
                continue;
            }
            let Some(f) = self.model.gates.get(&g) else { continue };
            let mut out = Vec::new();
            refs(f, &mut out);
            for r in out {
                if r.starts_with("GT-") {
                    *uses.entry(r.to_string()).or_default() += 1;
                    stack.push(r.to_string());
                }
            }
        }
        self.uses_left = uses;
    }

    /// Consume one planned reference to gate `id`; true when it was the
    /// last one (its cache entry can go).
    fn consume_use(&mut self, id: &str) -> bool {
        match self.uses_left.get_mut(id) {
            Some(n) if *n > 1 => { *n -= 1; false }
            Some(_) => { self.uses_left.remove(id); true }
            None => false,
        }
    }

    /// `--order rdfs`: before compiling `tops`, number the basic events in
    /// depth-first order visiting every formula's operands last-to-first.
    /// Variable order is the variable index, so this changes the BDD's
    /// shape (often much smaller, sometimes larger: V&V §5.5) but never the
    /// function: results agree to rounding (checked by the harness).
    /// The default (`dfs`) numbers events as compilation discovers them
    /// and does not call this.
    fn preorder_reverse(&mut self, tops: &[&str]) {
        fn operands(f: &Formula) -> Vec<&Formula> {
            match f {
                Formula::Ref(_) => vec![],
                Formula::Op(op) => match op {
                    FormulaOp::And(xs) | FormulaOp::Or(xs) | FormulaOp::Xor(xs) =>
                        xs.iter().collect(),
                    FormulaOp::Not(x) => vec![x.as_ref()],
                    FormulaOp::Atleast { of, .. } => of.iter().collect(),
                },
            }
        }
        fn visit(model: &Model, f: &Formula, order: &mut Vec<String>,
                 seen: &mut std::collections::HashSet<String>) {
            match f {
                Formula::Ref(id) => {
                    if !seen.insert(id.clone()) {
                        return;
                    }
                    if id.starts_with("BE-") {
                        order.push(id.clone());
                    } else if id.starts_with("GT-") {
                        if let Some(g) = model.gates.get(id) {
                            visit(model, g, order, seen);
                        }
                    }
                }
                _ => {
                    for x in operands(f).into_iter().rev() {
                        visit(model, x, order, seen);
                    }
                }
            }
        }
        let mut order = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for t in tops {
            visit(self.model, &Formula::Ref(t.to_string()), &mut order, &mut seen);
        }
        for b in order {
            if self.model.be_prob.contains_key(&b) {
                self.be_var(&b);
            }
        }
    }

    fn with_gc_threshold(mut self, n: usize) -> Self {
        self.gc_threshold = n;
        self.gc_initial = n;
        self
    }

    /// Enable dynamic reordering with this live-node threshold. Collection
    /// is the safe point that checks it, so the collection threshold is
    /// lowered to the reordering threshold when that is smaller.
    fn with_reorder(mut self, threshold: Option<usize>) -> Self {
        if let Some(t) = threshold {
            self.reorder = Some(ReorderState {
                threshold: t, initial: t, limits: reorder::SiftLimits::default(),
                runs: 0, last: (0, 0),
            });
            self.gc_initial = self.gc_initial.min(t.max(1));
            self.gc_threshold = self.gc_initial;
        }
        self
    }

    /// Safe point: collect garbage if the arena is over the threshold. The
    /// roots are the compiled gates (`gate_cache`) and every pinned handle;
    /// both are remapped. No other handle may be live across a call (callers
    /// pin their accumulators: see `compile`, and the event-tree loop).
    fn maybe_gc(&mut self) {
        if self.bdd.node_count() <= self.gc_threshold {
            return;
        }
        let mut roots: Vec<u32> = self.pinned.clone();
        roots.extend(self.gate_cache.values().copied());
        let map = self.bdd.gc(&roots);
        for h in self.pinned.iter_mut() {
            *h = Bdd::remap(&map, *h);
        }
        for h in self.gate_cache.values_mut() {
            *h = Bdd::remap(&map, *h);
        }
        self.gc_runs += 1;
        self.maybe_reorder();
        self.gc_threshold = self.gc_initial.max(2 * self.bdd.node_count());
    }

    /// Called right after a collection (the arena holds only live nodes):
    /// sift the variable order if the live BDD is over the threshold. The
    /// roots are the collection's; handles and the variable numbering are
    /// renumbered (old variable v becomes `perm[v]`, its new level).
    fn maybe_reorder(&mut self) {
        let Some(st) = self.reorder.as_mut() else { return };
        let live = self.bdd.node_count() - 2;
        if live == 0 || live < st.threshold {
            return;
        }
        let limits = st.limits;
        let mut roots: Vec<u32> = self.pinned.clone();
        let gates: Vec<String> = {
            let mut g: Vec<String> = self.gate_cache.keys().cloned().collect();
            g.sort();
            g
        };
        roots.extend(gates.iter().map(|g| self.gate_cache[g]));
        let (map, perm) = self.bdd.reorder(&roots, self.be_of_var.len(), limits);
        for h in self.pinned.iter_mut() {
            *h = Bdd::remap(&map, *h);
        }
        for h in self.gate_cache.values_mut() {
            *h = Bdd::remap(&map, *h);
        }
        let mut be_of_var = vec![String::new(); self.be_of_var.len()];
        for (v, id) in self.be_of_var.drain(..).enumerate() {
            be_of_var[perm[v] as usize] = id;
        }
        for (v, id) in be_of_var.iter().enumerate() {
            self.var_of_be.insert(id.clone(), v as u32);
        }
        self.be_of_var = be_of_var;
        let after = self.bdd.node_count() - 2;
        let st = self.reorder.as_mut().unwrap();
        st.runs += 1;
        st.last = (live, after);
        if st.initial > 0 {
            st.threshold = st.initial.max(2 * after);
        }
    }

    /// Replace the house-event overrides. A compiled gate is a function of
    /// the values of the house events it reaches (`gate_house_deps`), so
    /// when the effective value of some house events changes, exactly the
    /// cached gates reaching one of them are dropped; every other cached
    /// gate is still the BDD its formula compiles to and stays. BDD nodes
    /// are pure functions and stay shared.
    fn set_house(&mut self, overrides: &HashMap<String, bool>) -> Result<()> {
        for k in overrides.keys() {
            if !self.model.house.contains_key(k) {
                bail!("unknown house event {k}");
            }
        }
        if *overrides == self.house {
            return Ok(());
        }
        let model = self.model;
        let value = |m: &HashMap<String, bool>, k: &str| m.get(k).copied()
            .unwrap_or(model.house[k]);
        let changed: std::collections::HashSet<String> = self.house.keys()
            .chain(overrides.keys())
            .filter(|k| value(&self.house, k) != value(overrides, k))
            .cloned()
            .collect();
        self.house = overrides.clone();
        if changed.is_empty() {
            return Ok(());
        }
        let cached: Vec<String> = self.gate_cache.keys().cloned().collect();
        for g in cached {
            let deps = gate_house_deps(model, &g, &mut self.house_deps, &mut Vec::new());
            if deps.iter().any(|h| changed.contains(h)) {
                self.gate_cache.remove(&g);
                self.house_dropped += 1;
            } else {
                self.house_kept += 1;
            }
        }
        Ok(())
    }

    fn be_var(&mut self, id: &str) -> u32 {
        if let Some(&v) = self.var_of_be.get(id) {
            return v;
        }
        let v = self.be_of_var.len() as u32;
        self.var_of_be.insert(id.to_string(), v);
        self.be_of_var.push(id.to_string());
        v
    }

    fn compile_ref(&mut self, id: &str) -> Result<u32> {
        if id.starts_with("BE-") {
            if !self.model.be_prob.contains_key(id) {
                bail!("dangling basic event reference: {id}");
            }
            let v = self.be_var(id);
            return Ok(self.bdd.variable(v));
        }
        if id.starts_with("HE-") {
            let val = match self.house.get(id) {
                Some(v) => v,
                None => self
                    .model
                    .house
                    .get(id)
                    .ok_or_else(|| anyhow!("dangling house event reference: {id}"))?,
            };
            return Ok(if *val { bdd::ONE } else { bdd::ZERO });
        }
        if id.starts_with("GT-") {
            if let Some(&g) = self.gate_cache.get(id) {
                if self.consume_use(id) {
                    self.gate_cache.remove(id);
                }
                return Ok(g);
            }
            if self.in_progress.iter().any(|g| g == id) {
                bail!(
                    "cycle through gates: {} -> {id}",
                    self.in_progress.join(" -> ")
                );
            }
            let formula = self
                .model
                .gates
                .get(id)
                .ok_or_else(|| anyhow!("dangling gate reference: {id}"))?
                .clone();
            self.maybe_gc();
            self.in_progress.push(id.to_string());
            self.gates_compiled += 1;
            let f = self.compile(&formula)?;
            self.in_progress.pop();
            if !self.consume_use(id) {
                self.gate_cache.insert(id.to_string(), f);
            }
            return Ok(f);
        }
        bail!("reference with unknown prefix: {id}")
    }

    fn compile(&mut self, formula: &Formula) -> Result<u32> {
        Ok(match formula {
            Formula::Ref(id) => self.compile_ref(id)?,
            Formula::Op(op) => match op {
                // The accumulator is pinned: compiling an operand may reach
                // a GC safe point, which renumbers nodes.
                FormulaOp::And(xs) => self.fold(xs, bdd::ONE, Bdd::and)?,
                FormulaOp::Or(xs) => self.fold(xs, bdd::ZERO, Bdd::or)?,
                FormulaOp::Xor(xs) => {
                    self.coherent = false;
                    self.fold(xs, bdd::ZERO, Bdd::xor)?
                }
                FormulaOp::Not(x) => {
                    self.coherent = false;
                    let f = self.compile(x)?;
                    self.bdd.not(f)
                }
                FormulaOp::Atleast { k, of } => {
                    let base = self.pinned.len();
                    for x in of {
                        let f = self.compile(x)?;
                        self.pinned.push(f);
                    }
                    let inputs: Vec<u32> = self.pinned.drain(base..).collect();
                    self.bdd.atleast(*k, &inputs)
                }
            },
        })
    }

    /// Left fold of `op` over the compiled operands, with the accumulator
    /// pinned across each operand's compilation.
    fn fold(&mut self, xs: &[Formula], init: u32,
            op: fn(&mut Bdd, u32, u32) -> u32) -> Result<u32> {
        self.pinned.push(init);
        for x in xs {
            let f = self.compile(x)?;
            let slot = self.pinned.len() - 1;
            let acc = op(&mut self.bdd, self.pinned[slot], f);
            self.pinned[slot] = acc;
        }
        Ok(self.pinned.pop().unwrap())
    }
}

/// Monte Carlo options (`--samples`, `--seed`, `--keep-samples`).
#[derive(Clone)]
struct McOpts {
    samples: usize,
    seed: u64,
    keep: bool,
    sampling: Sampling,
    /// --importance-uncertainty K: per-iteration importance for the K
    /// events with the highest point Fussell–Vesely of each metric.
    importance_top: Option<usize>,
    /// --importance-events LIST: per-iteration importance for exactly these
    /// events (those each metric depends on), with the draws in the output
    /// so that separately quantified event trees can be combined per
    /// iteration (ci/importance.py).
    importance_events: Option<Vec<String>>,
}

/// Cut-set options (`--order-limit K`, `--prime-implicants`).
#[derive(Clone, Copy)]
struct CutOpts {
    /// Keep only cut sets / prime implicants with at most K literals.
    order_limit: Option<usize>,
    /// Fault trees: also compute prime implicants (the cut sets of
    /// non-coherent logic, with negated events).
    prime: bool,
}

/// Garbage-collection options (`--gc-threshold N`, `--gc-stats`).
#[derive(Clone, Copy)]
struct GcOpts {
    threshold: usize,
    stats: bool,
    /// `--order rdfs` (see Compiler::preorder_reverse); default dfs.
    order_rdfs: bool,
    /// `--reorder` / `--reorder-threshold N`: dynamic sifting (see
    /// Compiler::maybe_reorder); None: never.
    reorder: Option<usize>,
    /// Event trees: one compiler (BDD manager, gate cache) shared by every
    /// row of the tree (default), or a fresh one per row (`--compile
    /// per-row`, the behaviour before FR-38).
    shared: bool,
    /// Importance cofactors by one sweep of each plan (FR-50, default) or
    /// by two passes per variable (`--cofactors per-variable`).
    sweep: bool,
}

/// Default seed when `--seed` is not given (the repository's house seed);
/// always echoed in the output so a run is reproducible from it.
const DEFAULT_SEED: u64 = 20260708;

const SAMPLING_NOTE: &str = "simple random sampling; inverse CDF of one \
    uniform per quantity per iteration, keyed by (seed, quantity ID, \
    iteration); one sample per quantity per iteration shared by every \
    event that uses it (state-of-knowledge correlation)";
const LHS_NOTE: &str = "Latin hypercube sampling; each quantity's N \
    iterations visit its N equal-probability strata once each, in an order \
    keyed by (seed, quantity ID), jittered inside the stratum by a keyed \
    uniform; one sample per quantity per iteration shared by every event \
    that uses it (state-of-knowledge correlation); std_error_of_mean is the \
    simple-random-sampling formula, an upper bound for LHS up to a factor \
    N/(N-1)";

fn sampling_note(s: Sampling) -> &'static str {
    match s {
        Sampling::Srs => SAMPLING_NOTE,
        Sampling::Lhs { .. } => LHS_NOTE,
    }
}

// ---- Consequence-level importance (docs/quantification.md) --------------
//
// A sequence probability is multilinear in every basic-event probability,
// so P(seq) = p_x·P(seq|x=1) + (1−p_x)·P(seq|x=0) exactly, success branches
// (negated tops) included. A group of sequences (an end state, a metric) is
// a sum of sequence frequencies, hence
//     F(x=v) = Σ_j f_IE · P_j(x=v)
// exactly, and every standard importance measure follows from F, F(x=1)
// and F(x=0). A sequence whose BDD does not depend on x contributes its
// frequency unchanged to both. Sums across event trees are exact for the
// same reason (ci/importance.py).

/// Cofactor probabilities (BE id, P(seq | x=1), P(seq | x=0)) of one
/// sequence, for every basic event its BDD depends on.
/// (event, P(f | e = 1), P(f | e = 0)) for every event of the plan's
/// support: by the one-sweep method (FR-50, `sweep`), or by two passes per
/// variable (`--cofactors per-variable`, the reference; also the fallback
/// if a plan's variables were ever out of the BDD order).
fn sequence_cofactors(plan: &ProbPlan, p: &[f64], be_of_var: &[String], sweep: bool)
    -> Vec<(String, f64, f64)>
{
    if sweep {
        if let Some(all) = plan.all_cofactors(p) {
            return all.into_iter()
                .map(|(v, c1, c0)| (be_of_var[v as usize].clone(), c1, c0))
                .collect();
        }
    }
    let mut buf = Vec::new();
    plan.support().into_iter().map(|v| (
        be_of_var[v as usize].clone(),
        plan.eval_cofactor(p, v, true, &mut buf),
        plan.eval_cofactor(p, v, false, &mut buf),
    )).collect()
}

/// One basic event's conditional frequencies for a group of sequences.
struct ImpRow {
    event: String,
    f_true: f64,
    f_false: f64,
}

/// Exact group frequency F and, per basic event any member sequence
/// depends on, (F(x=1), F(x=0)). `seqs` holds (frequency, cofactors) of
/// the member sequences in the order the point total sums them, so F is
/// bit-identical to the reported metric value. Rows are sorted by event.
fn group_importance(ie_freq: f64, seqs: &[(f64, &[(String, f64, f64)])])
    -> (f64, Vec<ImpRow>)
{
    let f: f64 = seqs.iter().map(|s| s.0).sum();
    let events: std::collections::BTreeSet<&String> = seqs.iter()
        .flat_map(|s| s.1.iter().map(|c| &c.0)).collect();
    let lookup: Vec<HashMap<&str, (f64, f64)>> = seqs.iter()
        .map(|s| s.1.iter().map(|c| (c.0.as_str(), (c.1, c.2))).collect())
        .collect();
    let rows = events.into_iter().map(|x| {
        let (mut f1, mut f0) = (0.0, 0.0);
        for ((freq, _), cof) in seqs.iter().zip(&lookup) {
            match cof.get(x.as_str()) {
                Some(&(p1, p0)) => {
                    f1 += ie_freq * p1;
                    f0 += ie_freq * p0;
                }
                None => {
                    f1 += freq;
                    f0 += freq;
                }
            }
        }
        ImpRow { event: x.clone(), f_true: f1, f_false: f0 }
    }).collect();
    (f, rows)
}

/// (Birnbaum F1 − F0, Fussell–Vesely (F − F0)/F, RAW F1/F, RRW F/F0);
/// a ratio is None where its denominator is zero (RRW: F0 = 0 < F means
/// the group cannot occur without the event, i.e. RRW is infinite).
fn measures(f: f64, f1: f64, f0: f64) -> (f64, Option<f64>, Option<f64>, Option<f64>) {
    let fv = (f > 0.0).then(|| (f - f0) / f);
    let raw = (f > 0.0).then(|| f1 / f);
    let rrw = (f0 > 0.0).then(|| f / f0);
    (f1 - f0, fv, raw, rrw)
}

/// Rows ranked by Fussell–Vesely (undefined last), ties by event ID.
fn rank_by_fv(f: f64, rows: &[ImpRow]) -> Vec<&ImpRow> {
    let mut r: Vec<&ImpRow> = rows.iter().collect();
    r.sort_by(|a, b| {
        let (fa, fb) = (measures(f, a.f_true, a.f_false).1,
                        measures(f, b.f_true, b.f_false).1);
        match (fa, fb) {
            (Some(x), Some(y)) => y.partial_cmp(&x).unwrap(),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        }.then_with(|| a.event.cmp(&b.event))
    });
    r
}

fn importance_json(f: f64, rows: &[ImpRow], be_prob: &HashMap<String, f64>)
    -> serde_json::Value
{
    json!(rank_by_fv(f, rows).into_iter().map(|r| {
        let (b, fv, raw, rrw) = measures(f, r.f_true, r.f_false);
        json!({
            "event": r.event,
            "probability": be_prob[&r.event],
            "frequency_if_true_per_year": r.f_true,
            "frequency_if_false_per_year": r.f_false,
            "birnbaum_per_year": b,
            "fussell_vesely": fv,
            "raw": raw,
            "rrw": rrw,
        })
    }).collect::<Vec<_>>())
}

/// Distributions of one event's importance measures from per-iteration
/// group frequencies F_i and conditional frequencies F_i(x=1), F_i(x=0).
/// A ratio is summarized over the iterations where its denominator is
/// non-zero; the others are counted, never hidden.
fn importance_unc_json(f: &[f64], f1: &[f64], f0: &[f64]) -> serde_json::Value {
    let (mut fv, mut raw, mut rrw, mut bi) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut undef_f, mut undef_f0) = (0u64, 0u64);
    for i in 0..f.len() {
        let (b, v, r, w) = measures(f[i], f1[i], f0[i]);
        bi.push(b);
        match (v, r) {
            (Some(v), Some(r)) => { fv.push(v); raw.push(r); }
            _ => undef_f += 1,
        }
        match w {
            Some(w) => rrw.push(w),
            None => undef_f0 += 1,
        }
    }
    let summ = |xs: &[f64]| if xs.is_empty() { serde_json::Value::Null }
                             else { Summary::of(xs).to_json() };
    json!({
        "frequency_if_true_per_year": summ(f1),
        "frequency_if_false_per_year": summ(f0),
        "birnbaum_per_year": summ(&bi),
        "fussell_vesely": summ(&fv),
        "raw": summ(&raw),
        "rrw": summ(&rrw),
        "iterations_with_zero_frequency": undef_f,
        "iterations_with_zero_frequency_if_false": undef_f0,
    })
}

fn opt_fmt(x: Option<f64>, w: usize) -> String {
    match x {
        Some(v) => format!("{v:>w$.4e}"),
        None => format!("{:>w$}", "inf/undef"),
    }
}

/// Every basic event's point probability as the engine uses it (after
/// failure-model conversion and CCF expansion), sorted by ID; lets tools
/// such as the viewer display the engine's numbers instead of recomputing.
fn be_probabilities_json(model: &Model) -> serde_json::Value {
    let sorted: std::collections::BTreeMap<&String, &f64> = model.be_prob.iter().collect();
    json!(sorted)
}

fn quantities_json(s: &Sampler) -> serde_json::Value {
    json!(s.quantities().iter().map(|q| json!({
        "key": q.key,
        "distribution": q.dist.name(),
        "point": q.point,
    })).collect::<Vec<_>>())
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let usage = "usage: canopy <model-dir> <FT-ID|ET-ID> \
                 [--house HE-ID=bool] [--param PAR-ID=value] [--mcs-limit N] \
                 [--prob-only] [--json] \
                 [--samples N [--seed S] [--sampling srs|lhs] [--keep-samples] \
                 [--importance-uncertainty K]] \
                 [--order-limit K] [--prime-implicants] [--truncated CUTOFF \
                 [--upper-budget N] [--lower-budget N] [--lost-budget N]] \
                 [--truncated-relative R] \
                 [--gc-threshold N] [--gc-stats] [--order dfs|rdfs] \
                 [--reorder] [--reorder-threshold N] [--compile shared|per-row] \
                 [--cofactors sweep|per-variable]";
    let model_dir = PathBuf::from(args.next().ok_or_else(|| anyhow!(usage))?);
    let target = args.next().ok_or_else(|| anyhow!(usage))?;

    let mut mcs_limit: Option<usize> = Some(1000);
    let mut json_out = false;
    let mut prob_only = false;
    let mut house_overrides: Vec<(String, bool)> = Vec::new();
    let mut param_overrides: Vec<(String, f64)> = Vec::new();
    let mut samples: Option<usize> = None;
    let mut seed: Option<u64> = None;
    let mut keep = false;
    let mut method = String::from("srs");
    let mut importance_top: Option<usize> = None;
    let mut importance_events: Option<Vec<String>> = None;
    let mut method_given = false;
    let mut gc = GcOpts { threshold: DEFAULT_GC_THRESHOLD, stats: false, order_rdfs: false,
                          reorder: None, shared: true, sweep: true };
    let mut cuts = CutOpts { order_limit: None, prime: false };
    let mut truncated: Option<f64> = None;
    let mut relative: Option<f64> = None;
    let mut upper_budget: Option<usize> = None;
    let mut lower_budget: Option<usize> = None;
    let mut lost_budget: Option<usize> = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--house" => {
                let kv = args.next().ok_or_else(|| anyhow!("--house HE-ID=bool"))?;
                let (k, v) = kv
                    .split_once('=')
                    .ok_or_else(|| anyhow!("--house HE-ID=bool"))?;
                house_overrides.push((k.to_string(), v.parse()?));
            }
            "--param" => {
                let kv = args.next().ok_or_else(|| anyhow!("--param PAR-ID=value"))?;
                let (k, v) = kv.split_once('=').ok_or_else(|| anyhow!("--param PAR-ID=value"))?;
                let v: f64 = v.parse().map_err(|_| anyhow!("--param {k}: not a number"))?;
                if !(v >= 0.0 && v.is_finite()) {
                    bail!("--param {k}: needs a finite value >= 0");
                }
                param_overrides.push((k.to_string(), v));
            }
            "--mcs-limit" => {
                mcs_limit = Some(args.next().unwrap_or_default().parse()?);
            }
            "--json" => json_out = true,
            "--prob-only" => prob_only = true,
            "--samples" => {
                let n: usize = args.next().unwrap_or_default().parse()
                    .map_err(|_| anyhow!("--samples needs a positive integer"))?;
                if n == 0 {
                    bail!("--samples needs a positive integer");
                }
                samples = Some(n);
            }
            "--seed" => {
                seed = Some(args.next().unwrap_or_default().parse()
                    .map_err(|_| anyhow!("--seed needs an unsigned 64-bit integer"))?);
            }
            "--keep-samples" => keep = true,
            "--sampling" => {
                method = args.next().unwrap_or_default();
                if method != "srs" && method != "lhs" {
                    bail!("--sampling must be srs or lhs");
                }
            }
            "--gc-threshold" => {
                gc.threshold = args.next().unwrap_or_default().parse()
                    .map_err(|_| anyhow!("--gc-threshold needs a node count \
                                          (0 disables collection)"))?;
                if gc.threshold == 0 {
                    gc.threshold = usize::MAX;
                }
            }
            "--gc-stats" => gc.stats = true,
            "--upper-budget" => {
                upper_budget = Some(args.next().unwrap_or_default().parse()
                    .map_err(|_| anyhow!("--upper-budget needs a node count \
                                          (0: the sum bound only)"))?);
            }
            "--lower-budget" => {
                lower_budget = Some(args.next().unwrap_or_default().parse()
                    .map_err(|_| anyhow!("--lower-budget needs a node count \
                                          (0: unlimited)"))?);
            }
            "--lost-budget" => {
                lost_budget = Some(args.next().unwrap_or_default().parse()
                    .map_err(|_| anyhow!("--lost-budget needs a node count \
                                          (0: covering terms only)"))?);
            }
            "--reorder" => {
                gc.reorder.get_or_insert(DEFAULT_REORDER_THRESHOLD);
            }
            "--reorder-threshold" => {
                gc.reorder = Some(args.next().unwrap_or_default().parse()
                    .map_err(|_| anyhow!("--reorder-threshold needs a live-node count \
                                          (0: at every safe point)"))?);
            }
            "--compile" => match args.next().as_deref() {
                Some("shared") => gc.shared = true,
                Some("per-row") => gc.shared = false,
                _ => bail!("--compile must be shared or per-row"),
            },
            "--cofactors" => match args.next().as_deref() {
                Some("sweep") => gc.sweep = true,
                Some("per-variable") => gc.sweep = false,
                _ => bail!("--cofactors must be sweep or per-variable"),
            },
            "--order" => match args.next().as_deref() {
                Some("dfs") => gc.order_rdfs = false,
                Some("rdfs") => gc.order_rdfs = true,
                _ => bail!("--order must be dfs or rdfs"),
            },
            "--order-limit" => {
                let k: usize = args.next().unwrap_or_default().parse()
                    .map_err(|_| anyhow!("--order-limit needs a positive integer"))?;
                if k == 0 {
                    bail!("--order-limit needs a positive integer");
                }
                cuts.order_limit = Some(k);
            }
            "--prime-implicants" => cuts.prime = true,
            "--truncated" => {
                let c: f64 = args.next().unwrap_or_default().parse()
                    .map_err(|_| anyhow!("--truncated needs a probability cut-off"))?;
                if !(0.0..1.0).contains(&c) {
                    bail!("--truncated needs a cut-off in [0, 1)");
                }
                truncated = Some(c);
            }
            "--truncated-relative" => {
                let r: f64 = args.next().unwrap_or_default().parse()
                    .map_err(|_| anyhow!("--truncated-relative needs a ratio"))?;
                if !(r > 0.0 && r < 1.0) {
                    bail!("--truncated-relative needs a ratio in (0, 1)");
                }
                relative = Some(r);
            }
            "--importance-uncertainty" => {
                let k: usize = args.next().unwrap_or_default().parse()
                    .map_err(|_| anyhow!("--importance-uncertainty needs a \
                                          positive number of events"))?;
                if k == 0 {
                    bail!("--importance-uncertainty needs a positive number of events");
                }
                importance_top = Some(k);
            }
            "--importance-events" => {
                let list: Vec<String> = args.next().unwrap_or_default().split(',')
                    .map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                if list.is_empty() {
                    bail!("--importance-events needs a comma-separated list of basic events");
                }
                importance_events = Some(list);
            }
            other => bail!("unknown argument {other}"),
        }
    }
    method_given |= method != "srs";
    if samples.is_none() && (seed.is_some() || keep || method_given || importance_top.is_some()
                             || importance_events.is_some()) {
        bail!("--seed, --sampling, --keep-samples, --importance-uncertainty and \
               --importance-events only apply with --samples N");
    }
    if (importance_top.is_some() || importance_events.is_some())
        && (prob_only || !target.starts_with("ET-"))
    {
        bail!("--importance-uncertainty and --importance-events apply to event trees \
               without --prob-only");
    }
    if importance_top.is_some() && importance_events.is_some() {
        bail!("give --importance-uncertainty K or --importance-events LIST, not both");
    }
    let mc = samples.map(|n| McOpts {
        samples: n,
        seed: seed.unwrap_or(DEFAULT_SEED),
        keep,
        sampling: if method == "lhs" { Sampling::Lhs { n: n as u64 } } else { Sampling::Srs },
        importance_top,
        importance_events: importance_events.clone(),
    });

    if !param_overrides.is_empty() && samples.is_some() {
        bail!("--param changes a point value; with --samples the parameter's \
               distribution would no longer have it as its mean: not supported");
    }
    let mut model = Model::load_with(&model_dir, &param_overrides)?;
    for (k, v) in house_overrides {
        model.set_house(&k, v)?;
    }

    if prob_only {
        mcs_limit = Some(0);
    }
    // FR-44: several event trees in one process, `ET-A,ET-B,...` — one
    // model load, one compiler shared by all of them (unless --compile
    // per-row), their results printed as one JSON object keyed by tree ID.
    let targets: Vec<&str> = target.split(',').collect();
    if targets.len() > 1 {
        if !json_out {
            bail!("several event trees need --json: their results are one JSON \
                   object keyed by event tree ID");
        }
        let mut seen = std::collections::HashSet::new();
        for t in &targets {
            if !t.starts_with("ET-") {
                bail!("several targets are event trees only, not {t:?}");
            }
            if !seen.insert(*t) {
                bail!("event tree {t} listed twice");
            }
        }
    }
    let print_results = |all: serde_json::Map<String, serde_json::Value>| -> Result<()> {
        if targets.len() == 1 {
            if let Some(v) = all.get(targets[0]) {
                println!("{}", serde_json::to_string_pretty(v)?);
            }
        } else {
            println!("{}", serde_json::to_string_pretty(&serde_json::Value::Object(all))?);
        }
        Ok(())
    };
    if truncated.is_none() && relative.is_none() {
        if upper_budget.is_some() {
            bail!("--upper-budget applies only with --truncated or --truncated-relative");
        }
        if lower_budget.is_some() {
            bail!("--lower-budget applies only with --truncated or --truncated-relative");
        }
        if lost_budget.is_some() {
            bail!("--lost-budget applies only with --truncated or --truncated-relative");
        }
    }
    let budgets = Budgets { upper: upper_budget.unwrap_or(DEFAULT_UPPER_BUDGET),
                            lower: lower_budget.unwrap_or(DEFAULT_LOWER_BUDGET),
                            lost: lost_budget.unwrap_or(DEFAULT_LOST_BUDGET) };
    if let Some(r) = relative {
        if truncated.is_some() {
            bail!("give --truncated CUTOFF or --truncated-relative R, not both");
        }
        if samples.is_some() || cuts.prime {
            bail!("--truncated-relative applies without --samples or --prime-implicants");
        }
        if !target.starts_with("FT-") {
            bail!("--truncated-relative applies to fault trees (an event tree's rows \
                   have no single top to be relative to): use --truncated CUTOFF");
        }
        let ft = model.fault_trees.get(target.as_str())
            .ok_or_else(|| anyhow!("fault tree {target} not found"))?;
        let (rc, pass) = relative_cutoff(&model, &ft.top_gate, r, cuts.order_limit,
                                         budgets)?;
        return truncated_fault_tree(&model, &target, rc.cutoff, cuts.order_limit,
                                    mcs_limit, json_out, budgets, Some(rc), pass);
    }
    if let Some(cutoff) = truncated {
        if samples.is_some() || cuts.prime {
            bail!("--truncated applies without --samples or --prime-implicants");
        }
        if target.starts_with("ET-") {
            let mut all = serde_json::Map::new();
            for t in &targets {
                if let Some(v) = truncated_event_tree(&model_dir, &model, t, cutoff,
                                                      cuts.order_limit, mcs_limit, json_out,
                                                      budgets, gc.stats)? {
                    all.insert(t.to_string(), v);
                }
            }
            return print_results(all);
        }
        return truncated_fault_tree(&model, &target, cutoff, cuts.order_limit,
                                    mcs_limit, json_out, budgets, None, None);
    }
    if target.starts_with("ET-") {
        let mut shared: Option<Compiler> = None;
        if targets.len() > 1 && gc.shared {
            // use counts over every row of every listed tree, so a gate
            // stays cached until its last use in any of them
            let (trees, _) = Model::load_event_trees(&model_dir)?;
            let mut chains_all = Vec::new();
            for t in &targets {
                let et = trees.get(*t).ok_or_else(|| anyhow!("event tree {t} not found"))?;
                chains_all.push(transfer_chains(&trees, et)?);
            }
            let tops: Vec<&str> = chains_all.iter()
                .flat_map(|ch| chain_tops(&trees, ch).into_iter().flatten())
                .collect();
            let mut c = Compiler::new(&model).with_gc_threshold(gc.threshold)
                .with_reorder(gc.reorder);
            c.plan_uses(&tops);
            if gc.order_rdfs {
                c.preorder_reverse(&tops);
            }
            shared = Some(c);
        }
        let mut all = serde_json::Map::new();
        for t in &targets {
            if let Some(v) = quantify_event_tree(&model_dir, &model, t, mcs_limit, json_out,
                                                 prob_only, mc.clone(), gc, cuts,
                                                 shared.as_mut())? {
                all.insert(t.to_string(), v);
            }
        }
        print_results(all)
    } else {
        quantify_fault_tree(model, &target, mcs_limit, json_out, prob_only, mc, gc, cuts)
    }
}

/// Truncated minimal-cut-set quantification of a coherent fault tree
/// (`--truncated CUTOFF`, docs/quantification.md "Hybrid quantification").
///
/// Gates are evaluated bottom-up into minimized ZBDD product sets over the
/// basic-event variables; after every gate (and every partial product of an
/// AND or vote gate) the products with probability below `cutoff`, or with
/// more than `order` events, are dropped and their probabilities summed. A
/// descendant of a dropped product contains it, so it is no more probable
/// and no longer: the retained set is exactly the minimal cut sets with
/// P ≥ cutoff and order ≤ K. Their union implies the top event (coherent
/// logic), so its exact probability — on a BDD built from the retained set
/// — is a lower bound on P(top); every lost scenario contains a dropped
/// product, so P(top) ≤ lower + Σ P(dropped).
struct Truncator<'m> {
    model: &'m Model,
    z: zbdd::Zbdd,
    /// Basic event -> ZBDD variable of its positive literal (2 · index, the
    /// encoding `Zbdd::enumerate` decodes; odd variables are never used).
    var_of: HashMap<String, u32>,
    be_of_var: Vec<String>,
    w: zbdd::Weights,
    cutoff: f64,
    order: Option<usize>,
    /// (gate, values of the house events it reaches) -> (retained set, lost
    /// terms): a gate's sets are a function of those values alone, so house
    /// configurations that agree on them share the entry (FR-49). The lost
    /// terms of a function are every product dropped, or covering term
    /// recorded, while building it and its operands: each lost scenario of
    /// the function contains one.
    memo: HashMap<(String, Vec<bool>), (u32, u32)>,
    /// Memo of `gate_house_deps`.
    house_deps: HashMap<String, Vec<String>>,
    /// House-event overrides in effect (event-tree rows, transfer hops).
    house: HashMap<String, bool>,
    /// Gates built, and memo entries reused under a house configuration
    /// other than the one they were built under (reported with --gc-stats).
    pub gates_built: usize,
    in_progress: Vec<String>,
    /// Node budget of the BDD on which `bounds` tightens the upper bound
    /// (FR-46); 0: the sum bound of FR-34 only.
    upper_budget: usize,
    /// Node budget of the BDD of the retained union, the lower bound
    /// (FR-56); 0: unlimited (always the whole retained set, FR-34).
    lower_budget: usize,
}

/// Default node budget for the tightened truncation upper bound: small
/// models never reach it; on Aralia's larger trees it costs up to about
/// half a gigabyte and a few seconds (docs/quantification.md).
const DEFAULT_UPPER_BUDGET: usize = 1 << 20;

/// Default node budget for exact lost terms (FR-58).
const DEFAULT_LOST_BUDGET: usize = 1 << 23;

/// An AND operand with nothing lost and at most this many cut sets
/// multiplies the lost terms of the other operands (FR-58), while the
/// product of such operands has at most `SMALL_PRODUCT` cut sets.
const SMALL_OPERAND: f64 = 16.0;
const SMALL_PRODUCT: f64 = 256.0;

/// Default node budget for the BDD of the retained union (FR-56): every
/// Aralia tree at CI's cut-off 1e-10 and every property-harness tree fits,
/// so their lower bounds stay the exact union (V&V FR-56 evidence).
const DEFAULT_LOWER_BUDGET: usize = 1 << 22;

/// Node budgets of a truncated quantification: the BDD of the retained
/// union (lower, FR-56), the BDD of its union with the lost terms (upper,
/// FR-46), and the ZBDD nodes exact lost terms may add (lost, FR-58).
#[derive(Clone, Copy)]
struct Budgets {
    upper: usize,
    lower: usize,
    lost: usize,
}

impl<'m> Truncator<'m> {
    fn new(model: &'m Model, cutoff: f64, order: Option<usize>) -> Self {
        Truncator {
            model, z: zbdd::Zbdd::new(), var_of: HashMap::new(), be_of_var: Vec::new(),
            w: zbdd::Weights::new(Vec::new()), cutoff, order, memo: HashMap::new(),
            house_deps: HashMap::new(), house: HashMap::new(), gates_built: 0,
            in_progress: Vec::new(), upper_budget: DEFAULT_UPPER_BUDGET,
            lower_budget: DEFAULT_LOWER_BUDGET,
        }.with_budgets(Budgets { upper: DEFAULT_UPPER_BUDGET, lower: DEFAULT_LOWER_BUDGET,
                                 lost: DEFAULT_LOST_BUDGET })
    }

    fn with_budgets(mut self, b: Budgets) -> Self {
        self.upper_budget = b.upper;
        self.lower_budget = b.lower;
        self.z.set_lost_budget(b.lost);
        self
    }

    /// Switch the house-event overrides. Memoized gates are keyed by the
    /// values of the house events they reach, so nothing is dropped: a gate
    /// is reused under any configuration giving those the same values.
    fn set_house(&mut self, overrides: &HashMap<String, bool>) -> Result<()> {
        for k in overrides.keys() {
            if !self.model.house.contains_key(k) {
                bail!("unknown house event {k}");
            }
        }
        self.house = overrides.clone();
        Ok(())
    }

    fn var(&mut self, id: &str) -> u32 {
        if let Some(&v) = self.var_of.get(id) {
            return v;
        }
        let v = 2 * self.be_of_var.len() as u32;
        self.var_of.insert(id.to_string(), v);
        self.be_of_var.push(id.to_string());
        let p = self.model.be_prob[id];
        self.w.push(p);
        self.w.push(1.0 - p);
        v
    }

    /// (kept, dropped) of truncating s.
    fn trunc(&mut self, s: u32) -> (u32, u32) {
        self.z.truncate(s, &mut self.w, self.cutoff, self.order)
    }

    /// Truncated product: kept products as `trunc(product(a, b))`, but
    /// built without the untruncated product (`Zbdd::product_truncated`);
    /// returns (kept, covering terms of the dropped products).
    fn product(&mut self, a: u32, b: u32) -> (u32, u32) {
        self.z.product_truncated(a, b, &mut self.w, self.cutoff, self.order)
    }

    fn gate(&mut self, id: &str) -> Result<(u32, u32)> {
        let deps = gate_house_deps(self.model, id, &mut self.house_deps, &mut Vec::new());
        let values = deps.iter()
            .map(|h| self.house.get(h).copied().unwrap_or(self.model.house[h]))
            .collect();
        let key = (id.to_string(), values);
        if let Some(&s) = self.memo.get(&key) {
            return Ok(s);
        }
        self.gates_built += 1;
        if self.in_progress.iter().any(|g| g == id) {
            bail!("cycle through gates: {} -> {id}", self.in_progress.join(" -> "));
        }
        let f = self.model.gates.get(id).ok_or_else(|| anyhow!("dangling gate {id}"))?.clone();
        self.in_progress.push(id.to_string());
        let s = self.formula(&f)?;
        self.in_progress.pop();
        self.memo.insert(key, s);
        self.z.trim_cache(1 << 22);
        Ok(s)
    }

    /// (the minimal cut sets of `f` with P ≥ cut-off and order ≤ K, the
    /// lost terms of building it): every set this returns is minimized and
    /// truncated, and every cut set of `f` contains a returned product or a
    /// returned lost term.
    fn formula(&mut self, f: &Formula) -> Result<(u32, u32)> {
        Ok(match f {
            Formula::Ref(id) if id.starts_with("BE-") => {
                if !self.model.be_prob.contains_key(id) {
                    bail!("dangling basic event {id}");
                }
                let v = self.var(id);
                let s = self.z.attach(v, zbdd::BASE);
                self.trunc(s)
            }
            Formula::Ref(id) if id.starts_with("HE-") => {
                let val = match self.house.get(id) {
                    Some(v) => *v,
                    None => *self.model.house.get(id)
                        .ok_or_else(|| anyhow!("dangling house event {id}"))?,
                };
                (if val { zbdd::BASE } else { zbdd::EMPTY }, zbdd::EMPTY)
            }
            Formula::Ref(id) => self.gate(id)?,
            Formula::Op(op) => match op {
                FormulaOp::Or(xs) => {
                    let (mut acc, mut lost) = (zbdd::EMPTY, zbdd::EMPTY);
                    for x in xs {
                        let (s, l) = self.formula(x)?;
                        acc = self.z.union(acc, s);
                        lost = self.z.union(lost, l);
                    }
                    // operands are truncated already; a union adds no product
                    (self.z.minimize(acc), lost)
                }
                FormulaOp::And(xs) => {
                    let mut parts = Vec::with_capacity(xs.len());
                    for x in xs {
                        parts.push(self.formula(x)?);
                    }
                    // FR-58: a cut set of the gate holds a cut set of every
                    // operand, so a lost term of one operand, or of a
                    // partial product, can be multiplied by any other
                    // operand whose cut sets are all known (nothing lost)
                    // and few. after[k]: the product of such operands from
                    // k on (BASE when there is none).
                    let small: Vec<bool> = parts.iter()
                        .map(|&(s, l)| l == zbdd::EMPTY && self.z.count(s) <= SMALL_OPERAND)
                        .collect();
                    let mut after = vec![zbdd::BASE; parts.len() + 1];
                    for k in (0..parts.len()).rev() {
                        after[k] = after[k + 1];
                        if small[k] {
                            let m = self.z.product(parts[k].0, after[k + 1]);
                            if self.z.count(m) <= SMALL_PRODUCT {
                                after[k] = m;
                            }
                        }
                    }
                    let (mut acc, mut lost) = (zbdd::BASE, zbdd::EMPTY);
                    for (k, &(s, l)) in parts.iter().enumerate() {
                        let (pr, d) = self.product(acc, s);
                        acc = self.z.minimize(pr);
                        // the operand's own lost terms: every small operand;
                        // the partial product's: those still to come
                        let l = self.z.multiply_lost(l, after[0], &mut self.w);
                        let d = self.z.multiply_lost(d, after[k + 1], &mut self.w);
                        lost = self.z.union(lost, l);
                        lost = self.z.union(lost, d);
                    }
                    (acc, lost)
                }
                FormulaOp::Atleast { k, of } => {
                    let mut sets = Vec::new();
                    let mut lost = zbdd::EMPTY;
                    for x in of {
                        let (s, l) = self.formula(x)?;
                        sets.push(s);
                        lost = self.z.union(lost, l);
                    }
                    // T(i, j): at least j of sets[i..], truncated at each step
                    let mut memo: HashMap<(usize, usize), u32> = HashMap::new();
                    fn t(tr: &mut Truncator, sets: &[u32], i: usize, j: usize,
                         memo: &mut HashMap<(usize, usize), u32>, lost: &mut u32) -> u32 {
                        if j == 0 {
                            return zbdd::BASE;
                        }
                        if sets.len() - i < j {
                            return zbdd::EMPTY;
                        }
                        if let Some(&r) = memo.get(&(i, j)) {
                            return r;
                        }
                        let with = t(tr, sets, i + 1, j - 1, memo, lost);
                        let (with, d) = tr.product(sets[i], with);
                        *lost = tr.z.union(*lost, d);
                        let without = t(tr, sets, i + 1, j, memo, lost);
                        let u = tr.z.union(with, without);
                        let r = tr.z.minimize(u);
                        memo.insert((i, j), r);
                        r
                    }
                    let r = t(self, &sets, 0, *k, &mut memo, &mut lost);
                    (r, lost)
                }
                FormulaOp::Not(_) | FormulaOp::Xor(_) => bail!(
                    "truncated quantification needs coherent logic (no not/xor); \
                     quantify this tree exactly"),
            },
        })
    }
}

/// Bounds of one function from its truncated construction.
struct TruncBounds {
    /// Exact probability of the union of the retained cut sets, or, when
    /// it does not fit the lower budget, the best lower bound on it (FR-56).
    lower: f64,
    /// min(1, an upper bound on that union + error) — lower + error when
    /// the union fits (FR-34) — or tighter (FR-46).
    upper: f64,
    /// Σ P over the lost terms not containing another term or a retained
    /// cut set.
    error: f64,
    bdd_nodes: usize,
    /// How `upper` was obtained (FR-46): "exact" (nothing lost and nothing
    /// left out of the lower bound: upper = lower), "sum" (the upper bound
    /// on the retained union + error), "hybrid" (the union of the cut sets
    /// on the lower bound's BDD with the lost terms of probability >=
    /// `split`, on a BDD, plus Σ P of the other lost terms and of the
    /// left-out cut sets) or "union" (every lost term in the union).
    method: &'static str,
    split: Option<f64>,
    /// How `lower` was obtained (FR-56): "exact" (every retained cut set),
    /// "partial" (the retained cut sets of probability >= `lower_split`,
    /// the most that fit the lower budget), "bonferroni" (degree-2
    /// Bonferroni over the most probable) or "single" (the most probable
    /// cut set alone): the largest of those computed.
    lower_method: &'static str,
    lower_split: Option<f64>,
    /// The upper bound on the retained union itself (P(top) <= it +
    /// `error`, before FR-46's tightening), how it was obtained (FR-70:
    /// "exact", "mincut", "sum", "partial" or "blocks") and, for "blocks",
    /// the blocks used and those whose union was exact.
    retained_upper: f64,
    retained_upper_method: &'static str,
    retained_blocks: (usize, usize),
    /// Retained cut sets left out of the lower bound's BDD.
    left_out: f64,
    /// Every lower bound computed when the union did not fit (FR-56).
    lower_candidates: Vec<(&'static str, f64, Option<f64>)>,
    /// Whether the lost terms were minimized and stripped of supersets of
    /// retained cut sets before summing (FR-34); false when that did not
    /// fit the work limit (FR-56): the error bound is then the plain sum.
    error_filtered: bool,
}

/// Most probable retained cut sets listed for the Bonferroni lower bound
/// and the min-cut upper bound when the retained union does not fit the
/// lower budget (FR-56).
const BOUND_CUT_SETS: usize = 1_000_000;

/// The Bonferroni bound's pair sum costs one merge per pair of cut sets
/// sharing an event (FR-58). It runs over the most probable cut sets whose
/// such pairs number at most `PAIR_WORK`, halving the list until they do,
/// and over at least `BOUND_MIN_CUT_SETS` (the fixed list before FR-58).
const PAIR_WORK: f64 = 2.0e8;
const BOUND_MIN_CUT_SETS: usize = 20_000;

/// Blocks of retained cut sets for the upper bound of FR-70. A block is
/// grown over the "shares an event" graph until it holds this many cut
/// sets; its own union is then computed exactly on a BDD, which is what
/// the min-cut bound cannot do for the whole set. Measured on the
/// synthetic full-scope benchmark (V&V §5.11): 1,024 keeps every block's
/// BDD well inside the lower budget and takes the bracket on P(R) from
/// 2.8% to 0.2% of its value.
const BLOCK_CUT_SETS: usize = 512;

/// A cap on the BDD attempts the block bound may make: a block whose
/// union does not fit the budget is halved and tried again, so a
/// pathological set could otherwise cost 2^9 attempts per block.
const BLOCK_ATTEMPTS: usize = 8;

/// A block's BDD is built within the lower budget, but never within less
/// than this: a block holds at most `BLOCK_CUT_SETS` cut sets, so its BDD
/// is small by construction (a few tens of kilobytes here), and a user who
/// sets a tiny `--lower-budget` to force the fallback path should still
/// get the better upper bound.
const BLOCK_MIN_BUDGET: usize = 4096;

/// Bounds on P(R), the probability of the retained union (FR-34, FR-56).
struct Lower {
    bdd: Bdd,
    memo: HashMap<u32, u32>,
    /// The retained cut sets on the BDD (`inside`) and the others
    /// (`outside`): P(R) <= P(inside) + Σ P(outside), used by FR-46.
    inside: u32,
    outside: u32,
    /// Lower bound on P(R), hence on P(top).
    p: f64,
    /// Upper bound on P(R): p itself when exact.
    upper: f64,
    /// How that upper bound was obtained: "exact" (the union fits),
    /// "mincut" (Esary-Proschan over single cut sets), "sum" (Σ P when
    /// the cut sets could not all be listed), "partial" (the cut sets on
    /// the lower bound's BDD plus Σ P of the others) or "blocks"
    /// (Esary-Proschan over blocks whose unions are exact, FR-70).
    upper_method: &'static str,
    /// Blocks the FR-70 bound used, and how many of their unions were
    /// exact; (0, 0) when it did not run.
    blocks: (usize, usize),
    method: &'static str,
    split: Option<f64>,
    /// Every lower bound computed when the union did not fit: (method,
    /// value, split); `p` is the largest.
    candidates: Vec<(&'static str, f64, Option<f64>)>,
}

/// Degree-2 Bonferroni lower bound on the union of cut sets of
/// independent events: P(∪ C_i) >= Σ P(C_i) − Σ_{i<j} P(C_i ∧ C_j)
/// (cut sets as sorted event indices).
fn bonferroni_lower(cuts: &[Vec<u32>], p_be: &[f64]) -> f64 {
    let s1: f64 = cuts.iter()
        .map(|cs| cs.iter().fold(1.0, |a, &v| a * p_be[v as usize])).sum();
    s1 - pair_sum_indexed(cuts, p_be)
}

/// For each event, the cut sets holding it (indices into `cuts`, ascending).
fn event_index(cuts: &[Vec<u32>], n_events: usize) -> Vec<Vec<u32>> {
    let mut index = vec![Vec::new(); n_events];
    for (i, cs) in cuts.iter().enumerate() {
        for &v in cs {
            index[v as usize].push(i as u32);
        }
    }
    index
}

/// Merges `pair_sum_indexed` would do on these cut sets: Σ over events of
/// the pairs of cut sets holding the event.
fn pair_work(cuts: &[Vec<u32>], n_events: usize) -> f64 {
    event_index(cuts, n_events).iter()
        .map(|l| l.len() as f64 * (l.len() as f64 - 1.0) / 2.0).sum()
}

/// `pair_sum` without visiting the pairs of disjoint cut sets (FR-58): for
/// those P(C_i ∧ C_j) = P(C_i) · P(C_j), so
///   Σ_{i<j} P(C_i ∧ C_j) = ((Σ P)² − Σ P²) / 2 + Σ_{pairs sharing an event}
///                           (P(C_i ∧ C_j) − P(C_i) · P(C_j)),
/// the second sum over the pairs found through an index of the cut sets by
/// event; a pair sharing several events is taken at its first common one.
fn pair_sum_indexed(cuts: &[Vec<u32>], p_be: &[f64]) -> f64 {
    let probs: Vec<f64> = cuts.iter()
        .map(|cs| cs.iter().fold(1.0, |a, &v| a * p_be[v as usize])).collect();
    let s1: f64 = probs.iter().sum();
    let sq: f64 = probs.iter().map(|q| q * q).sum();
    let mut corr = 0.0;
    for (e, list) in event_index(cuts, p_be.len()).iter().enumerate() {
        for (n, &i) in list.iter().enumerate() {
            let a = &cuts[i as usize];
            for &j in &list[n + 1..] {
                let b = &cuts[j as usize];
                // P(C_i ∧ C_j) / (P(C_i) P(C_j)) = 1 / Π over shared events
                let (mut x, mut y, mut shared, mut first) = (0, 0, 1.0, u32::MAX);
                while x < a.len() && y < b.len() {
                    if a[x] < b[y] {
                        x += 1;
                    } else if b[y] < a[x] {
                        y += 1;
                    } else {
                        if first == u32::MAX {
                            first = a[x];
                        }
                        shared *= p_be[a[x] as usize];
                        x += 1;
                        y += 1;
                    }
                }
                if first as usize == e {
                    let pp = probs[i as usize] * probs[j as usize];
                    corr += pp / shared - pp;
                }
            }
        }
    }
    (s1 * s1 - sq) / 2.0 + corr
}

/// Min-cut upper bound on the union of cut sets of independent events,
/// 1 − Π (1 − P(C_i)): the C_i are increasing events, hence associated, so
/// P(∩ not C_i) >= Π P(not C_i) (Esary and Proschan 1963). Computed as
/// −expm1(Σ ln1p(−P(C_i))): the direct form cancels catastrophically for
/// small probabilities (an absolute error near 1e-16, so 1e-7 relative at
/// 1e-9, either way; V&V D-38). Never above Σ P(C_i), itself a bound.
fn min_cut_upper(probs: &[f64]) -> f64 {
    let s: f64 = probs.iter().map(|&q| (-q).ln_1p()).sum();
    let mcub = -s.exp_m1();
    mcub.min(probs.iter().sum())
}

/// Σ_{i<j} P(C_i ∧ C_j) for independent events: the product of the
/// probabilities of the events of C_i ∪ C_j (cut sets as sorted indices).
/// Every pair visited: the reference `pair_sum_indexed` is tested against.
#[cfg(test)]
fn pair_sum(cuts: &[Vec<u32>], p_be: &[f64]) -> f64 {
    let mut s2 = 0.0;
    for i in 0..cuts.len() {
        let a = &cuts[i];
        for b in &cuts[i + 1..] {
            let (mut x, mut y, mut q) = (0, 0, 1.0);
            while x < a.len() || y < b.len() {
                let v = if y == b.len() || (x < a.len() && a[x] < b[y]) {
                    x += 1;
                    a[x - 1]
                } else if x == a.len() || b[y] < a[x] {
                    y += 1;
                    b[y - 1]
                } else {
                    x += 1;
                    y += 1;
                    a[x - 1]
                };
                q *= p_be[v as usize];
            }
            s2 += q;
        }
    }
    s2
}

impl<'m> Truncator<'m> {
    /// Bounds on P(R). When the retained union fits the lower budget on a
    /// BDD (always, with budget 0): its exact probability, both ways
    /// (FR-34's lower bound, unchanged). Otherwise (FR-56) the best of
    /// three lower bounds, each <= P(R) <= P(top):
    ///   * "partial": the exact union of the most probable retained cut
    ///     sets that fit (the split walking down by decades, as FR-46's);
    ///   * "bonferroni": Σ P(C_i) − Σ_{i<j} P(C_i ∧ C_j) over the
    ///     `BOUND_CUT_SETS` most probable cut sets (degree-2 Bonferroni,
    ///     a lower bound on their union);
    ///   * "single": the most probable cut set alone;
    /// and the better of two upper bounds: P(inside) + Σ P(outside), and
    /// the min-cut upper bound 1 − Π(1 − P(C_i)) over every retained cut
    /// set (valid for coherent logic with independent events, Esary and
    /// Proschan 1963; Σ P(C_i) when there are more than `BOUND_CUT_SETS`).
    fn lower(&mut self, set: u32, p_be: &[f64]) -> Lower {
        let mut bdd = Bdd::new();
        let mut memo = HashMap::new();
        let budget = if self.lower_budget == 0 { usize::MAX } else { self.lower_budget };
        // the whole set first: when it fits, the result is FR-34's exactly
        if let Some(r) = zbdd_to_bdd_within(&self.z, set, &mut bdd, &mut memo, budget) {
            let p = bdd.probability(r, p_be);
            return Lower { bdd, memo, inside: set, outside: zbdd::EMPTY, p, upper: p,
                           upper_method: "exact", blocks: (0, 0), method: "exact",
                           split: None, candidates: Vec::new() };
        }
        drop(bdd);
        // partial: start afresh (the attempt's nodes would count against
        // the budget) with the most probable decades
        let (min_p, max_p) = self.z.prob_range(set, &mut self.w);
        let mut part: Option<(u32, u32, f64, f64)> = None;
        let mut pbdd = Bdd::new();
        let mut pmemo = HashMap::new();
        let mut c = max_p;
        loop {
            let Some((hi, lo)) = self.z.split_within(set, &mut self.w, c,
                                                     budget.saturating_mul(4))
                else { break };
            let Some(r) = zbdd_to_bdd_within(&self.z, hi, &mut pbdd, &mut pmemo, budget)
                else { break };
            part = Some((hi, lo, pbdd.probability(r, p_be), c));
            if lo == zbdd::EMPTY || c == 0.0 {
                break;
            }
            c = if c / 10.0 < min_p { 0.0 } else { c / 10.0 };
        }
        // Bonferroni over the most probable cut sets; min-cut upper bound
        let n = self.z.count(set);
        // (most probable first)
        let mut cuts: Vec<Vec<u32>> = self.z.top_products(set, Some(BOUND_CUT_SETS), None,
                                                          self.w.p())
            .into_iter().map(|pr| { let mut v = pr.pos; v.sort_unstable(); v }).collect();
        let all_listed = cuts.len() as f64 == n;
        // the pair sum over the most probable cut sets it can afford
        let mut m = cuts.len();
        while m > BOUND_MIN_CUT_SETS && pair_work(&cuts[..m], p_be.len()) > PAIR_WORK {
            m = (m / 2).max(BOUND_MIN_CUT_SETS);
        }
        let mut most = cuts[..m].to_vec();
        most.sort();
        let bonferroni = bonferroni_lower(&most, p_be);
        drop(most);
        // sums in content order, whatever the listing order
        cuts.sort();
        let probs: Vec<f64> = cuts.iter()
            .map(|cs| cs.iter().fold(1.0, |a, &v| a * p_be[v as usize])).collect();
        let (mut upper, mut upper_method) = if all_listed {
            (min_cut_upper(&probs), "mincut")
        } else {
            (self.z.sum_prob(set, self.w.p()), "sum")
        };
        // FR-70: the same bound over blocks of cut sets instead of single
        // ones. Σ P over the cut sets that could not be listed covers them.
        let unlisted = if all_listed { 0.0 }
                       else { (self.z.sum_prob(set, self.w.p())
                               - probs.iter().fold(0.0, |a, p| a + p)).max(0.0) };
        let mut blocks = (0, 0);
        if let Some((b, made)) = self.block_upper(&cuts, &probs, p_be,
                                                  budget.max(BLOCK_MIN_BUDGET)) {
            blocks = made;
            if (b + unlisted).min(1.0) < upper {
                upper = (b + unlisted).min(1.0);
                upper_method = "blocks";
            }
        }
        let mut candidates = Vec::new();
        let (inside, outside, mut p, mut method, split) = match part {
            Some((hi, lo, pp, c)) => {
                let partial = pp + self.z.sum_prob(lo, self.w.p());
                if partial < upper {
                    upper = partial;
                    upper_method = "partial";
                }
                candidates.push(("partial", pp, Some(c)));
                (hi, lo, pp, "partial", Some(c))
            }
            None => (zbdd::EMPTY, set, 0.0, "single", None),
        };
        candidates.push(("bonferroni", bonferroni, None));
        candidates.push(("single", max_p, None));
        if bonferroni > p {
            (p, method) = (bonferroni, "bonferroni");
        }
        if max_p > p {
            (p, method) = (max_p, "single");
        }
        let (bdd, memo) = if inside == zbdd::EMPTY { (Bdd::new(), HashMap::new()) }
                          else { (pbdd, pmemo) };
        Lower { bdd, memo, inside, outside, p, upper: upper.max(p), upper_method, blocks,
                method, split: (method == "partial").then_some(split).flatten(), candidates }
    }

    /// FR-70: the min-cut upper bound taken over BLOCKS of cut sets.
    ///
    /// A cut set's indicator is an increasing function of independent
    /// basic events, so any family of them is associated (Esary, Proschan
    /// and Walkup 1967): P(∩ Ḡ_j) >= Π P(Ḡ_j), hence
    ///
    ///     P(R) = P(∪_j G_j) <= 1 − Π_j (1 − P(G_j))
    ///
    /// for ANY partition of the retained cut sets into blocks G_j — not
    /// only for independent ones. Singleton blocks give the min-cut bound
    /// (Esary and Proschan 1963) exactly; one block gives P(R) itself. So
    /// the bound is as tight as the budget allows: blocks are grown over
    /// the "shares an event" graph, most probable cut set first, up to
    /// `BLOCK_CUT_SETS`, and each block's own union is computed exactly on
    /// a BDD within `budget`. A block whose union does not fit is halved
    /// and its halves combined by the same inequality, down to a single
    /// cut set (exact) or to `BLOCK_ATTEMPTS` failures, after which the
    /// block falls back to the min-cut bound over its members. The blocks
    /// are combined by `min_cut_upper` itself — the bound IS the min-cut
    /// bound, over blocks instead of single cut sets — which keeps the
    /// non-cancelling arithmetic of D-38 (V&V D-48: 1 − Π(1 − P_j)
    /// computed directly loses the leading digits of a small result).
    ///
    /// None when nothing can be gained (fewer than two cut sets, or every
    /// block a singleton). Returns the bound and (blocks, blocks whose
    /// union was exact).
    fn block_upper(&mut self, cuts: &[Vec<u32>], probs: &[f64], p_be: &[f64],
                   budget: usize) -> Option<(f64, (usize, usize))> {
        let n = cuts.len();
        if n < 2 {
            return None;
        }
        let mut by_var: HashMap<u32, Vec<u32>> = HashMap::new();
        for (i, cs) in cuts.iter().enumerate() {
            for &v in cs {
                by_var.entry(v).or_default().push(i as u32);
            }
        }
        let mut order: Vec<u32> = (0..n as u32).collect();
        order.sort_by(|&a, &b| probs[b as usize].total_cmp(&probs[a as usize]));
        let mut block_of = vec![u32::MAX; n];
        let mut blocks: Vec<Vec<u32>> = Vec::new();
        for &s in &order {
            if block_of[s as usize] != u32::MAX {
                continue;
            }
            let b = blocks.len() as u32;
            block_of[s as usize] = b;
            let mut members = vec![s];
            let mut head = 0;
            // breadth first over the cut sets sharing an event with one
            // already in the block
            'grow: while head < members.len() {
                let x = members[head];
                head += 1;
                for &v in &cuts[x as usize] {
                    for &y in by_var.get(&v).map_or(&[][..], |w| w.as_slice()) {
                        if block_of[y as usize] == u32::MAX {
                            block_of[y as usize] = b;
                            members.push(y);
                            if members.len() >= BLOCK_CUT_SETS {
                                break 'grow;
                            }
                        }
                    }
                }
            }
            blocks.push(members);
        }
        if blocks.len() == n {
            return None;              // nothing shares an event: the min-cut bound
        }
        // the bound is the min-cut bound over the blocks' probabilities,
        // through the same non-cancelling arithmetic (V&V D-38, D-48)
        let mut block_p = Vec::with_capacity(blocks.len());
        let mut exact = 0;
        for i in 0..blocks.len() {
            let members = std::mem::take(&mut blocks[i]);
            let mut attempts = BLOCK_ATTEMPTS;
            block_p.push(self.block_probability(cuts, probs, p_be, &members, budget,
                                                &mut attempts, &mut exact));
            blocks[i] = members;
        }
        // outward by a few ulps: the bound must stay above the union it
        // bounds even where the blocks reproduce it exactly (V&V D-48)
        Some(((min_cut_upper(&block_p) * (1.0 + 8.0 * f64::EPSILON)).min(1.0),
              (blocks.len(), exact)))
    }

    /// The probability of one block's union: exact on a BDD within
    /// `budget`, else the same bound over its two halves, else (out of
    /// attempts) the min-cut bound over its members.
    fn block_probability(&mut self, cuts: &[Vec<u32>], probs: &[f64], p_be: &[f64],
                         members: &[u32], budget: usize, attempts: &mut usize,
                         exact: &mut usize) -> f64 {
        if members.len() == 1 {
            *exact += 1;
            return probs[members[0] as usize];
        }
        if *attempts > 0 {
            *attempts -= 1;
            let set = self.zbdd_of(cuts, members);
            let mut bdd = Bdd::new();
            let mut memo = HashMap::new();
            if let Some(r) = zbdd_to_bdd_within(&self.z, set, &mut bdd, &mut memo, budget) {
                *exact += 1;
                return bdd.probability(r, p_be);
            }
            let (a, b) = members.split_at(members.len() / 2);
            let pa = self.block_probability(cuts, probs, p_be, a, budget, attempts, exact);
            let pb = self.block_probability(cuts, probs, p_be, b, budget, attempts, exact);
            return (min_cut_upper(&[pa, pb]) * (1.0 + 8.0 * f64::EPSILON)).min(1.0);
        }
        min_cut_upper(&members.iter().map(|&i| probs[i as usize]).collect::<Vec<_>>())
    }

    /// The ZBDD of the products `members` names. `cuts` holds basic-event
    /// variables, ascending (as `lower` sorts them); ZBDD variable 2v is
    /// basic-event variable v, and a literal must precede every variable
    /// of the set it is attached to, so the product is built from its last
    /// variable back.
    fn zbdd_of(&mut self, cuts: &[Vec<u32>], members: &[u32]) -> u32 {
        let mut set = zbdd::EMPTY;
        for &i in members {
            let mut p = zbdd::BASE;
            for &v in cuts[i as usize].iter().rev() {
                p = self.z.attach(2 * v, p);
            }
            set = self.z.union(set, p);
        }
        set
    }

    /// Error bound: Σ P over the lost terms, after dropping every term that
    /// contains another (its scenarios are counted by the smaller one) or
    /// contains a retained cut set (its scenarios are in the retained set);
    /// lower bound: `lower` (FR-34, FR-56); upper bound: `lower`'s bound on
    /// P(R) + error, or tighter (FR-46).
    fn bounds(&mut self, set: u32, lost: u32) -> TruncBounds {
        // FR-56: filtering the lost terms only tightens the error bound (Σ P
        // over every lost term still bounds the lost scenarios), so it runs
        // within a work limit and is skipped when it does not fit
        let steps = if self.lower_budget == 0 { usize::MAX }
                    else { self.lower_budget.saturating_mul(16) };
        let filtered = self.z.minimize_within(lost, steps)
            .and_then(|m| self.z.nonsupersets_within(m, set, steps));
        let error_filtered = filtered.is_some();
        let lost = filtered.unwrap_or(lost);
        self.z.trim_cache(1 << 22);
        let error = self.z.sum_prob(lost, self.w.p());
        let p_be: Vec<f64> = self.be_of_var.iter().map(|b| self.model.be_prob[b]).collect();
        let Lower { mut bdd, mut memo, inside, outside, p: lower, upper: upper_r,
                    upper_method: retained_upper_method, blocks: retained_blocks,
                    method: lower_method, split: lower_split, candidates: lower_candidates }
            = self.lower(set, &p_be);
        let left_out = self.z.sum_prob(outside, self.w.p());
        // P(top) <= P(R) + error, P(R) <= upper_r: with nothing left out,
        // upper_r = lower and this is FR-34's lower + error.
        let mut upper = (upper_r + error).min(1.0);
        let (mut method, mut split) =
            (if lost == zbdd::EMPTY && outside == zbdd::EMPTY { "exact" } else { "sum" }, None);
        // FR-46: every cut set contains a retained cut set or a lost term
        // (FR-34), so for any split c, P(top) <= P(I ∪ L≥c) + Σ P(L<c) +
        // Σ P(O) — the cut sets inside the lower bound with the lost terms
        // of probability >= c computed exactly, the others and the retained
        // cut sets left out of the lower bound (FR-56) by the union bound.
        // c walks down by decades from the most probable lost term while
        // that BDD fits the budget (nodes built once, shared between
        // splits); the tightest value is kept. It is never looser than the
        // sum bound (c = ∞).
        if lost != zbdd::EMPTY && self.upper_budget > 0 {
            let (min_p, max_p) = self.z.prob_range(lost, &mut self.w);
            let mut c = max_p;
            loop {
                // a work limit too: the split of a huge lost set can take time
                // proportional to its number of products (V&V D-24)
                let Some((hi, lo)) = self.z.split_within(lost, &mut self.w, c,
                                                         self.upper_budget.saturating_mul(4))
                    else { break };
                let u = self.z.union(inside, hi);
                let Some(r) = zbdd_to_bdd_within(&self.z, u, &mut bdd, &mut memo,
                                                 self.upper_budget) else { break };
                let cand = (bdd.probability(r, &p_be) + self.z.sum_prob(lo, self.w.p())
                            + left_out)
                    .min(1.0).max(lower);
                if cand < upper {
                    upper = cand;
                    (method, split) = if lo == zbdd::EMPTY { ("union", None) }
                                      else { ("hybrid", Some(c)) };
                }
                if lo == zbdd::EMPTY {
                    break;
                }
                c = if c / 10.0 < min_p { 0.0 } else { c / 10.0 };
            }
        }
        TruncBounds { lower, upper, error, bdd_nodes: bdd.node_count(), method, split,
                      lower_method, lower_split, left_out: self.z.count(outside),
                      lower_candidates, error_filtered, retained_upper: upper_r,
                      retained_upper_method, retained_blocks }
    }
}

/// BDD of the union of the products of ZBDD `s` (positive literals only:
/// ZBDD variable 2v = BDD variable v, so the orders agree): node (v, lo, hi)
/// is lo ∨ (v ∧ hi) = ite(v, lo ∨ hi, lo), one OR per ZBDD node. Within a
/// node budget: None as soon as the arena exceeds `budget` nodes (what was
/// built stays, shared by a later call); usize::MAX for no budget.
fn zbdd_to_bdd_within(z: &zbdd::Zbdd, s: u32, bdd: &mut Bdd, memo: &mut HashMap<u32, u32>,
                      budget: usize) -> Option<u32> {
    if s == zbdd::EMPTY {
        return Some(bdd::ZERO);
    }
    if s == zbdd::BASE {
        return Some(bdd::ONE);
    }
    if let Some(&r) = memo.get(&s) {
        return Some(r);
    }
    if bdd.node_count() > budget {
        return None;
    }
    let (v, lo, hi) = z.parts(s);
    let l = zbdd_to_bdd_within(z, lo, bdd, memo, budget)?;
    let h = zbdd_to_bdd_within(z, hi, bdd, memo, budget)?;
    assert!(v % 2 == 0, "negated literal in a cut-set ZBDD");
    // the apply cache is a memo: keep it within a few times the budget, so
    // that the budget bounds memory and not only the arena (FR-56)
    if bdd.apply_cache_len() > budget.saturating_mul(4) {
        bdd.clear_apply_cache();
    }
    let lh = bdd.or(l, h);
    let r = bdd.branch(v / 2, l, lh);
    memo.insert(s, r);
    Some(r)
}

/// The absolute cut-off of `--truncated-relative R` (FR-47).
#[derive(Clone, Copy)]
struct RelativeCutoff {
    ratio: f64,
    /// min(R × `reference`, `estimation_cutoff`): at most R × P(top), so
    /// the result retains every minimal cut set with P >= R × P(top).
    cutoff: f64,
    /// A lower bound on P(top): the retained union of the estimation pass.
    reference: f64,
    /// The cut-off of that pass.
    estimation_cutoff: f64,
}

/// `--truncated-relative R`: truncate first at the cut-off R (P(top) <= 1),
/// then at R/100, R/10⁴, ... until a pass retains something; that pass's
/// lower bound L <= P(top) makes R × L a cut-off no higher than R × P(top).
/// The cut-off is min(R × L, the pass's own cut-off): when the pass is
/// already at least as fine, it is returned for reuse — it retains every
/// cut set at or above its cut-off, and a second, coarser pass could only
/// lose information (V&V D-23). Nothing retained and nothing lost means
/// P(top) = 0: cut-off 0.
#[allow(clippy::type_complexity)]
fn relative_cutoff<'m>(model: &'m Model, top_gate: &str, ratio: f64, order: Option<usize>,
                       budgets: Budgets)
    -> Result<(RelativeCutoff, Option<(Truncator<'m>, u32, u32)>)>
{
    let top = Formula::Ref(top_gate.to_string());
    let mut c = ratio;
    loop {
        let mut tr = Truncator::new(model, c, order)
            .with_budgets(Budgets { upper: 0, ..budgets });
        let (set, lost) = tr.formula(&top)?;
        let b = tr.bounds(set, lost);
        if b.lower > 0.0 {
            let cutoff = (ratio * b.lower).min(c);
            let rc = RelativeCutoff { ratio, cutoff, reference: b.lower, estimation_cutoff: c };
            return Ok((rc, (cutoff == c).then_some((tr, set, lost))));
        }
        if b.error == 0.0 || c < f64::MIN_POSITIVE {
            return Ok((RelativeCutoff { ratio, cutoff: 0.0, reference: 0.0,
                                        estimation_cutoff: c }, None));
        }
        c /= 100.0;
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn truncated_fault_tree<'m>(model: &'m Model, ft_id: &str, cutoff: f64, order: Option<usize>,
                            mcs_limit: Option<usize>, json_out: bool, budgets: Budgets,
                            relative: Option<RelativeCutoff>,
                            pass: Option<(Truncator<'m>, u32, u32)>)
    -> Result<()>
{
    let ft = model.fault_trees.get(ft_id).ok_or_else(|| anyhow!("fault tree {ft_id} not found"))?;
    let top_gate = ft.top_gate.clone();
    let (mut tr, set, lost) = match pass {
        // the relative cut-off's estimation pass, at this very cut-off
        Some((t, set, lost)) => (t.with_budgets(budgets), set, lost),
        None => {
            let mut t = Truncator::new(model, cutoff, order).with_budgets(budgets);
            let (set, lost) = t.formula(&Formula::Ref(top_gate.clone()))?;
            (t, set, lost)
        }
    };
    let b = tr.bounds(set, lost);
    let (lower, upper, error_bound) = (b.lower, b.upper, b.error);
    let (method, split) = (b.method, b.split);
    let (lower_method, lower_split, left_out) = (b.lower_method, b.lower_split, b.left_out);
    let error_filtered = b.error_filtered;
    let retained_upper_method = b.retained_upper_method;
    let retained_blocks = b.retained_blocks;
    let retained_upper = b.retained_upper;
    let lower_candidates: Vec<serde_json::Value> = b.lower_candidates.iter()
        .map(|(m, v, s)| json!({"method": m, "value": v, "split": s})).collect();
    let n_cuts = tr.z.count(set);
    let rare = tr.z.sum_prob(set, tr.w.p());
    let bdd_nodes = b.bdd_nodes;
    let p_be: Vec<f64> = tr.be_of_var.iter().map(|b| model.be_prob[b]).collect();
    // the most probable retained cut sets when there are more than the
    // limit (V&V D-26)
    let mut cuts: Vec<(f64, Vec<String>)> = tr.z.top_products(set, mcs_limit, None, tr.w.p())
        .into_iter()
        .map(|pr| {
            debug_assert!(pr.neg.is_empty());
            // the fold `truncate` decided on: ascending variable order
            let cp = pr.pos.iter().fold(1.0, |a, &v| a * p_be[v as usize]);
            (cp, pr.pos.iter().map(|&v| tr.be_of_var[v as usize].clone()).collect())
        })
        .collect();
    cuts.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap().then_with(|| a.1.cmp(&b.1)));
    if json_out {
        let mut out = json!({
            "type": "fault_tree",
            "id": ft_id,
            "top_gate": top_gate,
            "method": "truncated-mcs",
            "coherent": true,
            "cutoff": cutoff,
            "probability_lower_bound": lower,
            "probability_upper_bound": upper,
            "truncation_error_bound": error_bound,
            "upper_bound_method": method,
            "upper_bound_split": split,
            "lower_bound_method": lower_method,
            "lower_bound_split": lower_split,
            "cut_sets_outside_lower_bound": left_out,
            "truncation_error_filtered": error_filtered,
            "lower_bound_candidates": lower_candidates,
            "retained_upper_bound": retained_upper,
            "retained_upper_method": retained_upper_method,
            "retained_upper_blocks": if retained_upper_method == "blocks"
                { json!({"blocks": retained_blocks.0, "exact": retained_blocks.1}) }
                else { json!(null) },
            "retained_cut_sets": n_cuts,
            "rare_event_sum": rare,
            "bdd_nodes": bdd_nodes,
            "minimal_cut_sets": cuts.iter().map(|(cp, names)| json!({
                "probability": cp, "events": names })).collect::<Vec<_>>(),
            "basic_event_probabilities": be_probabilities_json(model),
        });
        if let Some(k) = order {
            out["order_limit"] = json!(k);
        }
        if let Some(rc) = relative {
            out["relative_cutoff"] = json!(rc.ratio);
            out["cutoff_reference"] = json!(rc.reference);
            out["estimation_cutoff"] = json!(rc.estimation_cutoff);
        }
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }
    println!("fault tree      : {ft_id} (top gate {top_gate})");
    if let Some(rc) = relative {
        println!("relative cut-off: {:e} x P(top): cut-off {cutoff:e} = {:e} x {:e}, a lower \
                  bound on P(top) from a pass at {:e}", rc.ratio, rc.ratio, rc.reference,
                 rc.estimation_cutoff);
    }
    println!("method          : truncated minimal cut sets, cut-off {cutoff:e}{}",
             order.map_or(String::new(), |k| format!(", order <= {k}")));
    println!("retained        : {n_cuts} minimal cut sets (rare-event sum {rare:.6e})");
    println!("P(top) bounds   : {lower:.6e} <= P(top) <= {upper:.6e}");
    match lower_method {
        "exact" => println!("                  (lower: exact probability of the retained cut \
                             sets' union;"),
        "partial" => println!("                  (lower: exact probability of the union of the \
                               retained cut sets of P >= {:.1e} on a BDD within the lower \
                               budget, {left_out} left out;", lower_split.unwrap_or(0.0)),
        "bonferroni" => println!("                  (lower: Σ P − Σ pairs (degree-2 Bonferroni) \
                                  over the most probable retained cut sets — their union \
                                  does not fit the lower budget;"),
        _ => println!("                  (lower: the most probable cut set alone — the \
                       retained union does not fit the lower budget;"),
    }
    if retained_upper_method == "blocks" {
        println!("                   upper on that union: 1 − Π(1 − P(block)) over \
                  {} blocks of retained cut sets, {} of them exact (FR-70);",
                 retained_blocks.0, retained_blocks.1);
    } else if retained_upper_method == "mincut" {
        println!("                   upper on that union: the min-cut bound over single \
                  cut sets;");
    }
    match method {
        "hybrid" | "union" => println!(
            "                   upper: the union with the lost terms{} on a BDD{}; \
             the sum bound is + {error_bound:.3e})",
            split.map_or(String::new(), |c| format!(" of P >= {c:.1e}")),
            if split.is_some() { ", + Σ P of the others" } else { "" }),
        _ => println!("                   upper: + {error_bound:.3e}, Σ P over the dropped \
                       products not covered by a retained cut set)"),
    }
    for (cp, names) in cuts.iter().take(20) {
        println!("  {:>12.4e}  {{{}}}", cp, names.join(", "));
    }
    Ok(())
}

/// Truncated quantification of an event tree (`--truncated CUTOFF` on an
/// ET): certified bounds on every sequence frequency and metric, for
/// coherent functional-event logic (docs/quantification.md).
///
/// A row (sequence, or chain of transfer hops) is F ∧ ¬S, where F is the
/// conjunction of its failed functional-event tops and S the disjunction of
/// its successful ones. Both F and G = F ∧ S are coherent, and
/// P(row) = P(F) − P(G) exactly (F ∧ ¬S and G partition F), so the
/// truncated bounds of the two (FR-34) give
/// P(row) ∈ [max(0, L_F − U_G), min(1, U_F − L_G)], exact at cut-off 0.
/// Lost terms: F's are its operands' plus its products'; G's are S's, the
/// products', and — standing for "a lost term of F together with a
/// retained cut set of S" — the cover (kept and lost) of the truncated
/// product of F's lost terms with S's retained set.
#[allow(clippy::too_many_arguments)]
fn truncated_event_tree(model_dir: &std::path::Path, model: &Model, et_id: &str, cutoff: f64,
                        order: Option<usize>, mcs_limit: Option<usize>, json_out: bool,
                        budgets: Budgets, stats: bool)
    -> Result<Option<serde_json::Value>>
{
    let (trees, metrics) = Model::load_event_trees(model_dir)?;
    let et = trees.get(et_id).ok_or_else(|| anyhow!("event tree {et_id} not found"))?;
    let ie = et.initiating_event.as_ref().ok_or_else(|| anyhow!(
        "{et_id} has no initiating event: it is a transfer-only tree, \
         quantified through the event trees that transfer into it"))?;
    let ie_freq = ie.frequency.value;
    let chains = transfer_chains(&trees, et)?;
    let mut coherent_memo = HashMap::new();
    for chain in &chains {
        for (t, sq) in &chain.hops {
            let tree = &trees[t];
            for (fe, d) in &tree.functional_events {
                if !matches!(tree.sequences[sq].path[fe], Outcome::Bypassed)
                    && !formula_coherent(model, &d.top_gate, &mut coherent_memo)
                {
                    bail!("truncated quantification needs coherent logic (no not/xor): \
                           {t}/{fe} (top {}) is not; quantify this tree exactly", d.top_gate);
                }
            }
        }
    }
    struct Row {
        id: String,
        end_state: String,
        transfer: Option<String>,
        transfer_path: Option<Vec<(String, String)>>,
        p_lo: f64,
        p_hi: f64,
        lo: f64,
        hi: f64,
        f: TruncBounds,
        g: TruncBounds,
        f_cuts: f64,
        g_cuts: f64,
        cuts: Vec<(f64, Vec<String>)>,
    }
    let mut tr = Truncator::new(model, cutoff, order).with_budgets(budgets);
    let mut rows: Vec<Row> = Vec::new();
    for chain in &chains {
        let id = chain.hops.iter().map(|h| h.1.as_str()).collect::<Vec<_>>().join(">");
        let mut house: HashMap<String, bool> = HashMap::new();
        let (mut f, mut lf) = (zbdd::BASE, zbdd::EMPTY);
        let (mut s_any, mut ls) = (zbdd::EMPTY, zbdd::EMPTY);
        let mut any_success = false;
        for (tree_id, seq_id) in &chain.hops {
            let tree = &trees[tree_id];
            let seq = &tree.sequences[seq_id];
            for (k, v) in &seq.house_events {
                house.insert(k.clone(), *v);
            }
            tr.set_house(&house)?;
            let mut fe_ids: Vec<&String> = tree.functional_events.keys().collect();
            fe_ids.sort();
            for fe in fe_ids {
                let top = Formula::Ref(tree.functional_events[fe].top_gate.clone());
                match seq.path[fe] {
                    Outcome::Bypassed => {}
                    Outcome::Failure => {
                        let (set, l) = tr.formula(&top)?;
                        let (pr, d) = tr.product(f, set);
                        f = tr.z.minimize(pr);
                        lf = tr.z.union(lf, l);
                        lf = tr.z.union(lf, d);
                    }
                    Outcome::Success => {
                        any_success = true;
                        let (set, l) = tr.formula(&top)?;
                        s_any = tr.z.union(s_any, set);
                        ls = tr.z.union(ls, l);
                    }
                }
            }
        }
        s_any = tr.z.minimize(s_any);
        // G = F ∧ S (false when the row has no success branch)
        let (g, lg) = if any_success {
            let (pr, d) = tr.product(f, s_any);
            let g = tr.z.minimize(pr);
            let (fk, fd) = tr.product(lf, s_any);   // lost of F with a kept of S
            let mut lg = tr.z.union(ls, d);
            lg = tr.z.union(lg, fk);
            lg = tr.z.union(lg, fd);
            (g, lg)
        } else {
            (zbdd::EMPTY, zbdd::EMPTY)
        };
        let fb = tr.bounds(f, lf);
        let gb = tr.bounds(g, lg);
        let lo = (fb.lower - gb.upper).max(0.0);
        let hi = (fb.upper - gb.lower).min(1.0).max(lo);
        let (last_tree, last_seq) = chain.hops.last().unwrap();
        let last = &trees[last_tree].sequences[last_seq];
        let p_be: Vec<f64> = tr.be_of_var.iter().map(|b| model.be_prob[b]).collect();
        // listed like the exact path's: none for an OK row (V&V D-20)
        let mut cuts: Vec<(f64, Vec<String>)> = if lists_cut_sets(&last.end_state) {
            tr.z.top_products(f, mcs_limit, None, tr.w.p()).into_iter()
                .map(|pr| {
                    let cp = pr.pos.iter().fold(1.0, |a, &v| a * p_be[v as usize]);
                    (ie_freq * cp, pr.pos.iter().map(|&v| tr.be_of_var[v as usize].clone()).collect())
                })
                .collect()
        } else {
            Vec::new()
        };
        cuts.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap().then_with(|| a.1.cmp(&b.1)));
        rows.push(Row {
            id,
            end_state: last.end_state.clone(),
            transfer: last.transfer.clone(),
            transfer_path: (chain.hops.len() > 1).then(|| chain.hops.clone()),
            p_lo: lo,
            p_hi: hi,
            lo: ie_freq * lo,
            hi: ie_freq * hi,
            f_cuts: tr.z.count(f),
            g_cuts: tr.z.count(g),
            f: fb,
            g: gb,
            cuts,
        });
    }
    if stats {
        eprintln!("truncation: {et_id}: {} gates built", tr.gates_built);
    }
    let metric_bounds: Vec<(String, String, f64, f64)> = metrics.iter().map(|m| {
        let (mut lo, mut hi) = (0.0, 0.0);
        for r in rows.iter().filter(|r| r.transfer.is_none() && m.end_states.contains(&r.end_state)) {
            lo += r.lo;
            hi += r.hi;
        }
        (m.id.clone(), m.label.clone(), lo, hi)
    }).collect();
    // Partition bounds (FR-42): the tree's own rows partition the outcome
    // space, so Σ lower <= 1 <= Σ upper unless the bounds are wrong; each
    // followed row's expansions bracket the same probability as the row.
    // Checked by ci/quantify.py, like the exact path's sums.
    let own = rows.iter().filter(|r| r.transfer_path.is_none());
    let part_lo: f64 = own.clone().map(|r| r.p_lo).sum();
    let part_hi: f64 = own.map(|r| r.p_hi).sum();
    let house_overrides = et.sequences.values().any(|s| !s.house_events.is_empty());
    let followed: Vec<Option<(f64, f64, bool)>> = chains.iter().map(|chain| {
        if !chain.followed {
            return None;
        }
        let head = &chain.hops[0];
        let under: Vec<usize> = chains.iter().enumerate()
            .filter(|(_, ch)| ch.hops.len() > 1 && &ch.hops[0] == head)
            .map(|(j, _)| j)
            .collect();
        let lo: f64 = under.iter().map(|&j| rows[j].p_lo).sum();
        let hi: f64 = under.iter().map(|&j| rows[j].p_hi).sum();
        let overrides = under.iter().any(|&j| chains[j].hops[1..].iter()
            .any(|(t, sq)| !trees[t].sequences[sq].house_events.is_empty()));
        Some((lo, hi, overrides))
    }).collect();
    if json_out {
        let mut out = json!({
            "type": "event_tree",
            "id": et_id,
            "method": "truncated-mcs",
            "cutoff": cutoff,
            "initiating_event": {"id": ie.id, "frequency_per_year": ie_freq},
            "sequences": rows.iter().zip(&followed).map(|(r, fol)| json!({
                "id": r.id,
                "end_state": r.end_state,
                "transfer": r.transfer,
                "transfer_path": r.transfer_path.as_ref().map(|hops| hops.iter()
                    .map(|(t, s)| json!({"event_tree": t, "sequence": s}))
                    .collect::<Vec<_>>()),
                "followed": fol.map(|(lo, hi, ov)| json!({
                    "probability_lower_bound": r.p_lo,
                    "probability_upper_bound": r.p_hi,
                    "sum_probability_lower_bound": lo,
                    "sum_probability_upper_bound": hi,
                    "per_sequence_house_overrides": ov,
                })),
                "probability_lower_bound": r.p_lo,
                "probability_upper_bound": r.p_hi,
                "frequency_lower_bound": r.lo,
                "frequency_upper_bound": r.hi,
                "failure_logic": {
                    "retained_cut_sets": r.f_cuts,
                    "probability_lower_bound": r.f.lower,
                    "probability_upper_bound": r.f.upper,
                    "upper_bound_method": r.f.method,
                    "lower_bound_method": r.f.lower_method,
                    "truncation_error_filtered": r.f.error_filtered,
                },
                "failure_and_success_logic": {
                    "retained_cut_sets": r.g_cuts,
                    "probability_lower_bound": r.g.lower,
                    "probability_upper_bound": r.g.upper,
                    "upper_bound_method": r.g.method,
                    "lower_bound_method": r.g.lower_method,
                    "truncation_error_filtered": r.g.error_filtered,
                },
                "cut_sets": r.cuts.iter().map(|(fq, names)| json!({
                    "frequency_per_year": fq, "events": names,
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "metrics": metric_bounds.iter().map(|(id, label, lo, hi)| json!({
                "id": id, "label": label, "value_lower_bound": lo, "value_upper_bound": hi,
            })).collect::<Vec<_>>(),
            "partition": {
                "sum_probability_lower_bound": part_lo,
                "sum_probability_upper_bound": part_hi,
                "per_sequence_house_overrides": house_overrides,
            },
            "basic_event_probabilities": be_probabilities_json(model),
        });
        if let Some(k) = order {
            out["order_limit"] = json!(k);
        }
        return Ok(Some(out));   // printed by the caller (FR-44)
    }
    println!("event tree      : {et_id} (initiator {} {ie_freq:e} /yr)", ie.id);
    println!("method          : truncated minimal cut sets, cut-off {cutoff:e}{}",
             order.map_or(String::new(), |k| format!(", order <= {k}")));
    println!("sequences       : frequency bounds (/yr); P = P(failures) − P(failures ∧ any success top)");
    for r in &rows {
        println!("  {:<24} {:<8} {:.6e} <= f <= {:.6e}{}", r.id, r.end_state, r.lo, r.hi,
                 r.transfer.as_ref().map_or(String::new(), |t| format!("  (transfer to {t})")));
    }
    for (id, label, lo, hi) in &metric_bounds {
        println!("metric {id} ({label}): {lo:.6e} <= value <= {hi:.6e} /yr");
    }
    println!("partition       : {part_lo:.15} <= sum of sequence probabilities <= {part_hi:.15}{}",
             if house_overrides { "  (per-sequence house overrides: need not bracket 1)" } else { "" });
    Ok(None)
}

fn quantify_fault_tree(
    model: Model,
    ft_id: &str,
    mcs_limit: Option<usize>,
    json_out: bool,
    prob_only: bool,
    mc: Option<McOpts>,
    gc: GcOpts,
    cut_opts: CutOpts,
) -> Result<()> {
    let ft = model
        .fault_trees
        .get(ft_id)
        .ok_or_else(|| anyhow!("fault tree {ft_id} not found"))?;
    let top_gate = ft.top_gate.clone();

    let mut c = Compiler::new(&model).with_gc_threshold(gc.threshold)
        .with_reorder(gc.reorder);
    c.plan_uses(&[top_gate.as_str()]);
    if gc.order_rdfs {
        c.preorder_reverse(&[top_gate.as_str()]);
    }
    let top = c.compile_ref(&top_gate)?;
    if gc.stats {
        eprintln!("gc: {ft_id}: {} collection(s), arena {} nodes after compilation, \
                   top BDD {} nodes, {} gates cached",
                  c.gc_runs, c.bdd.node_count(), c.bdd.prob_plan(top).len(),
                  c.gate_cache.len());
        if let Some(st) = &c.reorder {
            eprintln!("reorder: {ft_id}: {} reordering(s), last {} -> {} live nodes",
                      st.runs, st.last.0, st.last.1);
        }
    }
    let p: Vec<f64> = c.be_of_var.iter().map(|id| model.be_prob[id]).collect();
    let ptop = c.bdd.probability(top, &p);

    // Monte Carlo over the same BDD (before minsol/restrict grow the arena).
    let mut unc_json = serde_json::Value::Null;
    let mut unc_summary: Option<(Summary, u64, usize)> = None;
    if let Some(mc) = &mc {
        let plan = c.bdd.prob_plan(top);
        let mut buf = Vec::new();
        if plan.eval(&p, &mut buf).to_bits() != ptop.to_bits() {
            bail!("internal: flat probability plan disagrees with the \
                   recursive pass at the point values");
        }
        let (mut sampler, _) = Sampler::new(&model, &c.be_of_var, &[], mc.seed, mc.sampling)?;
        let mut probs = vec![0.0; c.be_of_var.len()];
        let mut draws = Vec::with_capacity(mc.samples);
        for i in 0..mc.samples as u64 {
            sampler.draw(i, &mut probs)?;
            draws.push(plan.eval(&probs, &mut buf));
        }
        let sm = Summary::of(&draws);
        let mut j = sm.to_json();
        j["samples"] = json!(mc.samples);
        j["seed"] = json!(mc.seed);
        j["sampling"] = json!(sampling_note(mc.sampling));
        j["method"] = json!(mc.sampling.name());
        j["clamped_probabilities"] = json!(sampler.clamped);
        j["quantities"] = quantities_json(&sampler);
        if mc.keep {
            j["draws"] = json!(draws);
        }
        unc_summary = Some((sm, sampler.clamped, sampler.quantities().len()));
        unc_json = j;
    }

    let mut cuts_out: Vec<(f64, Vec<String>)> = Vec::new();
    if c.coherent && mcs_limit != Some(0) {
        let ms = c.bdd.minsol(top);
        // the most probable cut sets when there are more than the limit
        // (V&V D-26)
        let cuts = c.bdd.top_paths(ms, mcs_limit, cut_opts.order_limit, &p);
        for cut in cuts {
            let cp: f64 = cut.iter().map(|&v| p[v as usize]).product();
            let names = cut
                .iter()
                .map(|&v| c.be_of_var[v as usize].clone())
                .collect();
            cuts_out.push((cp, names));
        }
        cuts_out.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
    }

    // Prime implicants (on request): the cut sets of non-coherent logic,
    // with negated events; equal to the minimal cut sets when coherent.
    let mut primes_out: Vec<(f64, Vec<String>, Vec<String>)> = Vec::new();
    if cut_opts.prime && mcs_limit != Some(0) {
        let mut z = zbdd::Zbdd::new();
        let pis = c.bdd.prime_implicants_upto(top, &mut z, cut_opts.order_limit);
        let lit_w: Vec<f64> = p.iter().flat_map(|&x| [x, 1.0 - x]).collect();
        for pr in z.top_products(pis, mcs_limit, cut_opts.order_limit, &lit_w) {
            let prob: f64 = pr.pos.iter().map(|&v| p[v as usize])
                .chain(pr.neg.iter().map(|&v| 1.0 - p[v as usize]))
                .product();
            let names = |vs: &[u32]| vs.iter().map(|&v| c.be_of_var[v as usize].clone())
                .collect::<Vec<_>>();
            primes_out.push((prob, names(&pr.pos), names(&pr.neg)));
        }
        // By probability, ties by content: deterministic.
        primes_out.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap()
            .then_with(|| (&a.1, &a.2).cmp(&(&b.1, &b.2))));
    }

    // Birnbaum from plan cofactors, no arena growth (V&V anomaly D-14: the
    // restrict-based path was exponential on shared DAGs): all of them in
    // one sweep of the plan (FR-50), or two passes per variable of the
    // support with `--cofactors per-variable`; exactly 0 outside the support.
    let mut imp: Vec<(String, f64)> = if prob_only {
        Vec::new()
    } else {
        let plan = c.bdd.prob_plan(top);
        let cof: HashMap<String, (f64, f64)> =
            sequence_cofactors(&plan, &p, &c.be_of_var, gc.sweep).into_iter()
                .map(|(e, c1, c0)| (e, (c1, c0)))
                .collect();
        c.be_of_var.iter()
            .map(|e| (e.clone(), cof.get(e).map_or(0.0, |(c1, c0)| c1 - c0)))
            .collect()
    };
    imp.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());

    if json_out {
        let mut out = json!({
            "type": "fault_tree",
            "id": ft_id,
            "top_gate": top_gate,
            "coherent": c.coherent,
            "probability": ptop,
            "bdd_nodes": c.bdd.node_count(),
            "minimal_cut_sets": cuts_out.iter().map(|(cp, names)| json!({
                "probability": cp, "events": names })).collect::<Vec<_>>(),
            "birnbaum": imp.iter().map(|(id, b)| json!({
                "event": id, "importance": b })).collect::<Vec<_>>(),
            "basic_event_probabilities": be_probabilities_json(&model),
        });
        if cut_opts.prime {
            out["prime_implicants"] = json!(primes_out.iter().map(|(pr, pos, neg)| json!({
                "probability": pr, "events": pos, "negated": neg,
            })).collect::<Vec<_>>());
        }
        if let Some(k) = cut_opts.order_limit {
            out["order_limit"] = json!(k);
        }
        if mc.is_some() {
            out["uncertainty"] = unc_json;
        }
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }

    println!("fault tree      : {ft_id} (top gate {top_gate})");
    println!("basic events    : {}", c.be_of_var.len());
    println!("BDD nodes       : {}", c.bdd.node_count());
    println!("P(top) exact    : {ptop:.6e}");
    if let (Some(mc), Some((sm, clamped, nq))) = (mc, &unc_summary) {
        println!(
            "uncertainty     : mean {:.4e}  5% {:.4e}  median {:.4e}  95% {:.4e}",
            sm.mean, sm.p05, sm.p50, sm.p95
        );
        println!(
            "                  {} samples, seed {}, {nq} uncertain quantities, \
             {clamped} clamped",
            mc.samples, mc.seed
        );
    }
    if c.coherent {
        println!("minimal cut sets: {}", cuts_out.len());
        for (cp, names) in &cuts_out {
            println!("  {:>12.4e}  {{{}}}", cp, names.join(", "));
        }
    } else {
        println!("minimal cut sets: skipped (non-coherent tree; --prime-implicants \
                  lists its prime implicants)");
    }
    if cut_opts.prime {
        println!("prime implicants: {}", primes_out.len());
        for (pr, pos, neg) in &primes_out {
            let lits: Vec<String> = pos.iter().cloned()
                .chain(neg.iter().map(|n| format!("¬{n}"))).collect();
            println!("  {:>12.4e}  {{{}}}", pr, lits.join(", "));
        }
    }
    println!("Birnbaum importance:");
    for (id, b) in imp {
        println!("  {:>12.4e}  {id}", b);
    }
    Ok(())
}

/// One row of an event tree's report: the hops (event tree ID, sequence
/// ID) whose functional-event outcomes are conjoined. A row of the tree
/// itself has one hop; a row reached through transfers has one hop per
/// tree visited. `followed` marks a row of the tree itself whose transfer
/// target is in the model (its expansions follow it in the list).
struct Chain {
    hops: Vec<(String, String)>,
    followed: bool,
}

/// The tree's rows in report order: each sequence of the tree (sorted by
/// ID), immediately followed, for a followed transfer, by its expansions
/// (depth first, target sequences sorted by ID). Intermediate followed
/// hops are not rows. A transfer cycle is an error.
/// Whether gate or event `id`'s formula DAG is free of NOT and XOR — the
/// same condition compilation records in `Compiler::coherent` (every
/// operand is compiled, so a NOT under a constant still counts), computed
/// from the model alone so that rows sharing one compiler each get their
/// own answer.
fn formula_coherent(model: &Model, id: &str, memo: &mut HashMap<String, bool>) -> bool {
    fn rec(model: &Model, f: &Formula, memo: &mut HashMap<String, bool>) -> bool {
        match f {
            Formula::Ref(id) => formula_coherent(model, id, memo),
            Formula::Op(op) => match op {
                FormulaOp::Not(_) | FormulaOp::Xor(_) => false,
                FormulaOp::And(xs) | FormulaOp::Or(xs) => xs.iter().all(|x| rec(model, x, memo)),
                FormulaOp::Atleast { of, .. } => of.iter().all(|x| rec(model, x, memo)),
            },
        }
    }
    if !id.starts_with("GT-") {
        return true;
    }
    if let Some(&c) = memo.get(id) {
        return c;
    }
    memo.insert(id.to_string(), true); // cycles are refused by compilation
    let c = model.gates.get(id).map_or(true, |f| rec(model, f, memo));
    memo.insert(id.to_string(), c);
    c
}

/// The house events a gate reaches through its formula and the gates it
/// references, sorted (memoized in `memo`: a pure function of the model's
/// structure, whatever the house values). A reference cycle contributes
/// nothing here; compiling the gate reports it.
fn gate_house_deps(model: &Model, id: &str, memo: &mut HashMap<String, Vec<String>>,
                   visiting: &mut Vec<String>) -> Vec<String> {
    fn refs<'f>(f: &'f Formula, out: &mut Vec<&'f str>) {
        match f {
            Formula::Ref(id) => out.push(id),
            Formula::Op(op) => match op {
                FormulaOp::And(xs) | FormulaOp::Or(xs) | FormulaOp::Xor(xs) =>
                    xs.iter().for_each(|x| refs(x, out)),
                FormulaOp::Not(x) => refs(x, out),
                FormulaOp::Atleast { of, .. } => of.iter().for_each(|x| refs(x, out)),
            },
        }
    }
    if let Some(d) = memo.get(id) {
        return d.clone();
    }
    let Some(formula) = model.gates.get(id) else { return Vec::new() };
    if visiting.iter().any(|v| v == id) {
        return Vec::new();
    }
    visiting.push(id.to_string());
    let mut rs = Vec::new();
    refs(formula, &mut rs);
    let mut out = std::collections::BTreeSet::new();
    for r in rs {
        if r.starts_with("HE-") {
            out.insert(r.to_string());
        } else if r.starts_with("GT-") {
            out.extend(gate_house_deps(model, r, memo, visiting));
        }
    }
    visiting.pop();
    let v: Vec<String> = out.into_iter().collect();
    memo.insert(id.to_string(), v.clone());
    v
}

/// Every functional-event top each row compiles, once per use, in the
/// compile loop's order (functional events sorted by ID), not the map's:
/// `preorder_reverse` numbers variables in visiting order, and a
/// hash-ordered list made `--order rdfs` on event trees vary from run to
/// run (V&V D-17).
fn chain_tops<'t>(trees: &'t HashMap<String, EventTreeDef>, chains: &[Chain])
    -> Vec<Vec<&'t str>>
{
    chains.iter().map(|chain| {
        chain.hops.iter().flat_map(|(t, sq)| {
            let tree = &trees[t];
            let seq = &tree.sequences[sq];
            let mut fes: Vec<(&String, &str)> = tree.functional_events.iter()
                .filter(|(fe, _)| !matches!(seq.path[*fe], Outcome::Bypassed))
                .map(|(fe, d)| (fe, d.top_gate.as_str()))
                .collect();
            fes.sort();
            fes.into_iter().map(|(_, top)| top).collect::<Vec<_>>()
        }).collect()
    }).collect()
}

/// Whether a sequence's listed cut sets are reported: every end state but
/// OK (a success outcome needs no failure explanation). One rule for the
/// exact and the truncated event-tree paths (V&V D-20).
fn lists_cut_sets(end_state: &str) -> bool {
    end_state != "OK"
}

fn transfer_chains(trees: &HashMap<String, EventTreeDef>, et: &EventTreeDef)
    -> Result<Vec<Chain>>
{
    fn expand(trees: &HashMap<String, EventTreeDef>, target: &str,
              prefix: Vec<(String, String)>, out: &mut Vec<Chain>) -> Result<()> {
        if prefix.iter().any(|(t, _)| t == target) {
            let path: Vec<String> = prefix.iter()
                .map(|(t, s)| format!("{t}/{s}")).collect();
            bail!("transfer cycle: {} -> {target}", path.join(" -> "));
        }
        let tree = &trees[target];
        let mut ids: Vec<&String> = tree.sequences.keys().collect();
        ids.sort();
        for sid in ids {
            let mut hops = prefix.clone();
            hops.push((target.to_string(), sid.clone()));
            match &tree.sequences[sid].transfer {
                Some(t) if trees.contains_key(t) => expand(trees, t, hops, out)?,
                _ => out.push(Chain { hops, followed: false }),
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    let mut ids: Vec<&String> = et.sequences.keys().collect();
    ids.sort();
    for sid in ids {
        let hop = (et.id.clone(), sid.clone());
        match &et.sequences[sid].transfer {
            Some(t) if trees.contains_key(t) => {
                out.push(Chain { hops: vec![hop.clone()], followed: true });
                expand(trees, t, vec![hop], &mut out)?;
            }
            _ => out.push(Chain { hops: vec![hop], followed: false }),
        }
    }
    Ok(out)
}

/// Quantify one event tree exactly; with `json_out`, return its results
/// (the caller prints them), else print the text report and return None.
/// `ext`: a compiler shared with other event trees quantified in the same
/// process (FR-44; its use counts planned over all of them by the
/// caller) — else one compiler for this tree's rows (FR-38) or one per row.
#[allow(clippy::too_many_arguments)]
fn quantify_event_tree<'m>(
    model_dir: &std::path::Path,
    model: &'m Model,
    et_id: &str,
    mcs_limit: Option<usize>,
    json_out: bool,
    prob_only: bool,
    mc: Option<McOpts>,
    gc: GcOpts,
    cut_opts: CutOpts,
    mut ext: Option<&mut Compiler<'m>>,
) -> Result<Option<serde_json::Value>> {
    let (trees, metrics) = Model::load_event_trees(model_dir)?;
    let et = trees
        .get(et_id)
        .ok_or_else(|| anyhow!("event tree {et_id} not found"))?;
    let ie = et.initiating_event.as_ref().ok_or_else(|| anyhow!(
        "{et_id} has no initiating event: it is a transfer-only tree, \
         quantified through the event trees that transfer into it"))?;
    let ie_freq = ie.frequency.value;

    // ---- Rows: this tree's sequences, plus transfers followed -----------
    // A sequence of this tree whose `transfer` names an event tree of the
    // model is FOLLOWED: it expands into one row per sequence of the
    // target (recursively), each quantified exactly as the conjunction of
    // every hop's functional-event outcomes on one BDD, with the house
    // overrides of the hops accumulated (a later hop wins on conflict).
    // The followed row itself stays listed (partition bookkeeping) but is
    // aggregated nowhere; its expansions carry its frequency. A transfer
    // whose target is not in the model is reported, not followed.
    let chains = transfer_chains(&trees, et)?;

    struct SeqResult {
        id: String,
        freq: f64,
        p_seq: f64,
        end_state: String,
        /// `transfer` of the last hop (Some: an unfollowed transfer, or a
        /// followed row of this tree).
        transfer: Option<String>,
        /// Full hop list for rows reached through a transfer, else None.
        transfer_path: Option<Vec<(String, String)>>,
        /// For a followed row of this tree: (Σ P over its expansions,
        /// whether any expansion hop carries per-sequence house overrides).
        followed: Option<(f64, bool)>,
        cut_sets: Vec<(f64, Vec<String>)>,
        /// --prime-implicants on non-coherent failure logic: (frequency,
        /// events, negated events).
        primes: Option<Vec<(f64, Vec<String>, Vec<String>)>>,
        cofactors: Vec<(String, f64, f64)>,
    }
    impl SeqResult {
        /// Counted in metrics and end-state groups: not a transfer row
        /// (FR-11: transfers are excluded; followed ones are carried by
        /// their expansions).
        fn aggregated(&self) -> bool {
            self.transfer.is_none()
        }
    }
    let mut results: Vec<SeqResult> = Vec::new();

    // Monte Carlo: one flat plan per row over a global variable list.
    let mut plans: Vec<ProbPlan> = Vec::new();
    let mut global_be: Vec<String> = Vec::new();
    let mut global_idx: HashMap<String, u32> = HashMap::new();

    let row_tops = chain_tops(&trees, &chains);
    // FR-38: one compiler for the whole tree — each functional-event top is
    // compiled once per house configuration, not once per row. Use counts
    // cover every row's references, so a gate stays cached until its last
    // use; rows are compiled in order and nothing else changes.
    let mut shared_c: Option<Compiler> = if gc.shared && ext.is_none() {
        let mut c = Compiler::new(model).with_gc_threshold(gc.threshold)
            .with_reorder(gc.reorder);
        let all: Vec<&str> = row_tops.iter().flatten().copied().collect();
        c.plan_uses(&all);
        if gc.order_rdfs {
            c.preorder_reverse(&all);
        }
        Some(c)
    } else {
        None
    };
    let mut coherent_memo: HashMap<String, bool> = HashMap::new();

    for (row, chain) in chains.iter().enumerate() {
        let id = chain.hops.iter().map(|h| h.1.as_str())
            .collect::<Vec<_>>().join(">");
        let tops = &row_tops[row];
        let mut own: Compiler;
        let c: &mut Compiler = match (ext.as_deref_mut(), shared_c.as_mut()) {
            (Some(e), _) => e,
            (None, Some(sc)) => sc,
            (None, None) => {
                own = Compiler::new(model).with_gc_threshold(gc.threshold)
                    .with_reorder(gc.reorder);
                own.plan_uses(tops);
                if gc.order_rdfs {
                    own.preorder_reverse(tops);
                }
                &mut own
            }
        };
        let row_coherent = tops.iter().all(|t| formula_coherent(&model, t, &mut coherent_memo));
        // A safe point between rows (nothing pinned yet): with a shared
        // compiler, rows whose tops are all cached compile no gate, so
        // without this the previous rows' conjunctions would never be
        // collected.
        c.maybe_gc();
        let mut house: HashMap<String, bool> = HashMap::new();
        // conj and fail_only live across compile_ref calls (GC safe
        // points): keep them pinned, read them back after each call.
        let base = c.pinned.len();
        c.pinned.push(bdd::ONE);
        c.pinned.push(bdd::ONE);
        for (tree_id, seq_id) in &chain.hops {
            let tree = &trees[tree_id];
            let seq = &tree.sequences[seq_id];
            for (k, v) in &seq.house_events {
                house.insert(k.clone(), *v);
            }
            c.set_house(&house)?;
            let mut fe_ids: Vec<&String> = tree.functional_events.keys().collect();
            fe_ids.sort();
            for fe in fe_ids {
                let top_gate = tree.functional_events[fe].top_gate.clone();
                match seq.path[fe] {
                    Outcome::Bypassed => {}
                    Outcome::Failure => {
                        let f = c.compile_ref(&top_gate)?;
                        let (cj, fo) = (c.pinned[base], c.pinned[base + 1]);
                        c.pinned[base] = c.bdd.and(cj, f);
                        c.pinned[base + 1] = c.bdd.and(fo, f);
                    }
                    Outcome::Success => {
                        let f = c.compile_ref(&top_gate)?;
                        let nf = c.bdd.not(f);
                        let cj = c.pinned[base];
                        c.pinned[base] = c.bdd.and(cj, nf);
                    }
                }
            }
        }
        let fail_only = c.pinned.pop().unwrap();
        let conj = c.pinned.pop().unwrap();
        if !gc.shared && c.coherent != row_coherent {
            bail!("internal: {id}: compiled coherence {} but syntactic {row_coherent}",
                  c.coherent);
        }
        if gc.stats {
            eprintln!("gc: {id}: {} collection(s), arena {} nodes", c.gc_runs,
                      c.bdd.node_count());
            eprintln!("gates: {id}: {} compiled; on house changes {} dropped, {} kept",
                      c.gates_compiled, c.house_dropped, c.house_kept);
            if let Some(st) = &c.reorder {
                eprintln!("reorder: {id}: {} reordering(s), last {} -> {} live nodes",
                          st.runs, st.last.0, st.last.1);
            }
        }
        let (last_tree, last_seq) = chain.hops.last().unwrap();
        let last = &trees[last_tree].sequences[last_seq];

        let p: Vec<f64> = c.be_of_var.iter().map(|id| model.be_prob[id]).collect();
        let p_seq = c.bdd.probability(conj, &p);
        let freq = ie_freq * p_seq;

        let mut cofactors = Vec::new();
        if mc.is_some() || !prob_only {
            let mut plan = c.bdd.prob_plan(conj);
            let mut buf = Vec::new();
            if plan.eval(&p, &mut buf).to_bits() != p_seq.to_bits() {
                bail!("internal: flat probability plan disagrees with the \
                       recursive pass for {id}");
            }
            // Importance: exact cofactors of this row (local numbering).
            if !prob_only {
                cofactors = sequence_cofactors(&plan, &p, &c.be_of_var, gc.sweep);
            }
            if mc.is_some() {
                let local: Vec<u32> = c.be_of_var.iter().map(|id| {
                    *global_idx.entry(id.clone()).or_insert_with(|| {
                        global_be.push(id.clone());
                        (global_be.len() - 1) as u32
                    })
                }).collect();
                plan.map_vars(|v| local[v as usize]);
                plans.push(plan);
            }
        }

        let mut cut_sets: Vec<(f64, Vec<String>)> = Vec::new();
        // Cut sets only for coherent sequence logic: minsol is invalid in
        // the presence of NOT/XOR (prime implicants would be required).
        // A tautological failure logic (e.g. a house event pinning a
        // functional event failed) yields the EMPTY cut set, consistent
        // with the fault-tree path: the sequence needs no component
        // failures. Suppressing it would leave a dominant sequence
        // unexplained. For a row reached through a transfer the failure
        // logic spans every hop (delete-term convention).
        if lists_cut_sets(&last.end_state) && row_coherent && mcs_limit != Some(0) {
            let ms = c.bdd.minsol(fail_only);
            for cut in c.bdd.top_paths(ms, mcs_limit, cut_opts.order_limit, &p) {
                let cp: f64 = cut.iter().map(|&v| p[v as usize]).product();
                let names = cut
                    .iter()
                    .map(|&v| c.be_of_var[v as usize].clone())
                    .collect();
                cut_sets.push((ie_freq * cp, names));
            }
            cut_sets.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
        }
        // Non-coherent failure logic: prime implicants on request (the
        // delete-term analogue: primes of the failure logic of every hop).
        let mut primes = None;
        if cut_opts.prime && last.end_state != "OK" && !row_coherent && mcs_limit != Some(0) {
            let mut z = zbdd::Zbdd::new();
            let pis = c.bdd.prime_implicants_upto(fail_only, &mut z, cut_opts.order_limit);
            let lit_w: Vec<f64> = p.iter().flat_map(|&x| [x, 1.0 - x]).collect();
            let mut out: Vec<(f64, Vec<String>, Vec<String>)> = z
                .top_products(pis, mcs_limit, cut_opts.order_limit, &lit_w)
                .into_iter()
                .map(|pr| {
                    let prob: f64 = pr.pos.iter().map(|&v| p[v as usize])
                        .chain(pr.neg.iter().map(|&v| 1.0 - p[v as usize]))
                        .product();
                    let names = |vs: &[u32]| vs.iter()
                        .map(|&v| c.be_of_var[v as usize].clone()).collect::<Vec<_>>();
                    (ie_freq * prob, names(&pr.pos), names(&pr.neg))
                })
                .collect();
            out.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap()
                .then_with(|| (&a.1, &a.2).cmp(&(&b.1, &b.2))));
            primes = Some(out);
        }

        results.push(SeqResult {
            id,
            freq,
            p_seq,
            end_state: last.end_state.clone(),
            transfer: last.transfer.clone(),
            transfer_path: (chain.hops.len() > 1).then(|| chain.hops.clone()),
            followed: None,
            cut_sets,
            primes,
            cofactors,
        });
    }
    // Followed rows: the probability their expansions sum to (equal to the
    // row's own probability when every target table partitions and no
    // expansion hop overrides house events; checked by ci/quantify.py).
    for (k, chain) in chains.iter().enumerate() {
        if !chain.followed {
            continue;
        }
        let head = &chain.hops[0];
        let under: Vec<usize> = chains.iter().enumerate()
            .filter(|(_, ch)| ch.hops.len() > 1 && &ch.hops[0] == head)
            .map(|(j, _)| j)
            .collect();
        let sum: f64 = under.iter().map(|&j| results[j].p_seq).sum();
        let overrides = under.iter().any(|&j| chains[j].hops[1..].iter()
            .any(|(t, sq)| !trees[t].sequences[sq].house_events.is_empty()));
        results[k].followed = Some((sum, overrides));
    }

    let metric_totals: Vec<(String, String, f64)> = metrics
        .iter()
        .map(|m| {
            let total: f64 = results
                .iter()
                .filter(|r| r.aggregated() && m.end_states.contains(&r.end_state))
                .map(|r| r.freq)
                .sum();
            (m.id.clone(), m.label.clone(), total)
        })
        .collect();

    // ---- Partition check -------------------------------------------------
    // A structurally complete, non-overlapping table (ci/validate.py) makes
    // Σ P(sequence) = 1 for any logic, unless per-sequence house-event
    // overrides change the logic of some sequences. Reported, and checked
    // by ci/quantify.py.
    let partition_sum: f64 = results.iter()
        .filter(|r| r.transfer_path.is_none())
        .map(|r| r.p_seq)
        .sum();
    let house_overrides = et.sequences.values().any(|s| !s.house_events.is_empty());

    // ---- Consequence-level importance -----------------------------------
    // Groups use the same membership and order as the point totals, so a
    // metric's F equals its reported value bit for bit (checked).
    let group = |pred: &dyn Fn(&str) -> bool| {
        let seqs: Vec<(f64, &[(String, f64, f64)])> = results.iter()
            .filter(|r| r.aggregated() && pred(&r.end_state))
            .map(|r| (r.freq, r.cofactors.as_slice()))
            .collect();
        group_importance(ie_freq, &seqs)
    };
    let mut metric_imp: Vec<(f64, Vec<ImpRow>)> = Vec::new();
    let mut end_state_imp: Vec<(String, f64, Vec<ImpRow>)> = Vec::new();
    if !prob_only {
        for (m, (id, _, total)) in metrics.iter().zip(&metric_totals) {
            let g = group(&|es| m.end_states.iter().any(|e| e == es));
            if g.0.to_bits() != total.to_bits() {
                bail!("internal: importance total for {id} disagrees with \
                       the metric value");
            }
            metric_imp.push(g);
        }
        let states: std::collections::BTreeSet<&String> = results.iter()
            .filter(|r| r.aggregated())
            .map(|r| &r.end_state)
            .collect();
        for es in states {
            let (f, rows) = group(&|e| e == es);
            end_state_imp.push((es.clone(), f, rows));
        }
    }

    // ---- Monte Carlo propagation ----------------------------------------
    // Sequence draws seq_draws[j][i] = f_IE(i) * P_j(i); metric draws sum
    // the qualifying sequences in the same order as the point totals.
    let mut seq_draws: Vec<Vec<f64>> = Vec::new();
    let mut metric_draws: Vec<Vec<f64>> = Vec::new();
    let mut ie_draws: Vec<f64> = Vec::new();
    let mut sampler_opt: Option<Sampler> = None;
    // Importance under uncertainty (--importance-uncertainty K): per metric,
    // for its K highest-FV events, F(x=1) and F(x=0) in every iteration,
    // from plan cofactors under the sampled probabilities (the point
    // method, iteration by iteration).
    struct ImpUnc {
        members: Vec<usize>,
        events: Vec<(String, u32)>,
        f1: Vec<Vec<f64>>,
        f0: Vec<Vec<f64>>,
    }
    let mut imp_unc: Vec<ImpUnc> = Vec::new();
    if let Some(mc) = &mc {
        let extra = [(ie.id.clone(), ie_freq, ie.frequency.uncertainty.clone())];
        let (mut sampler, extra_idx) =
            Sampler::new(&model, &global_be, &extra, mc.seed, mc.sampling)?;
        let ie_q = extra_idx[0];
        let mut probs = vec![0.0; global_be.len()];
        let mut buf = Vec::new();
        seq_draws = vec![Vec::with_capacity(mc.samples); plans.len()];
        let supports: Vec<std::collections::HashSet<u32>> = plans.iter()
            .map(|pl| pl.support().into_iter().collect())
            .collect();
        if mc.importance_top.is_some() || mc.importance_events.is_some() {
            if let Some(list) = &mc.importance_events {
                for e in list {
                    if !model.be_prob.contains_key(e) {
                        bail!("--importance-events: {e} is not a basic event of the model");
                    }
                }
            }
            for (m, (f, rows)) in metrics.iter().zip(&metric_imp) {
                let members: Vec<usize> = results.iter().enumerate()
                    .filter(|(_, r)| r.aggregated() && m.end_states.contains(&r.end_state))
                    .map(|(j, _)| j)
                    .collect();
                let events: Vec<(String, u32)> = match (&mc.importance_events, mc.importance_top) {
                    // the listed events this metric depends on (for the
                    // others F(x=1) = F(x=0) = F, which the combiner knows)
                    (Some(list), _) => list.iter()
                        .filter(|e| rows.iter().any(|r| r.event == **e))
                        .map(|e| (e.clone(), global_idx[e]))
                        .collect(),
                    (None, k) => rank_by_fv(*f, rows).into_iter()
                        .take(k.unwrap_or(0))
                        .map(|r| (r.event.clone(), global_idx[&r.event]))
                        .collect(),
                };
                let n = events.len();
                imp_unc.push(ImpUnc {
                    members,
                    events,
                    f1: vec![Vec::with_capacity(mc.samples); n],
                    f0: vec![Vec::with_capacity(mc.samples); n],
                });
            }
        }
        let mut pv = vec![0.0; plans.len()];
        for i in 0..mc.samples as u64 {
            sampler.draw(i, &mut probs)?;
            let f_ie = match ie_q {
                Some(q) => sampler.value(q),
                None => ie_freq,
            };
            ie_draws.push(f_ie);
            for (j, plan) in plans.iter().enumerate() {
                pv[j] = plan.eval(&probs, &mut buf);
                seq_draws[j].push(f_ie * pv[j]);
            }
            for iu in imp_unc.iter_mut() {
                for (e, (_, v)) in iu.events.iter().enumerate() {
                    let (mut f1, mut f0) = (0.0, 0.0);
                    for &j in &iu.members {
                        if supports[j].contains(v) {
                            f1 += f_ie * plans[j].eval_cofactor(&probs, *v, true, &mut buf);
                            f0 += f_ie * plans[j].eval_cofactor(&probs, *v, false, &mut buf);
                        } else {
                            f1 += f_ie * pv[j];
                            f0 += f_ie * pv[j];
                        }
                    }
                    iu.f1[e].push(f1);
                    iu.f0[e].push(f0);
                }
            }
        }
        for m in &metrics {
            let members: Vec<usize> = results
                .iter()
                .enumerate()
                .filter(|(_, r)| r.aggregated() && m.end_states.contains(&r.end_state))
                .map(|(j, _)| j)
                .collect();
            metric_draws.push((0..mc.samples)
                .map(|i| members.iter().map(|&j| seq_draws[j][i]).sum())
                .collect());
        }
        sampler_opt = Some(sampler);
    }

    if json_out {
        let mut out = json!({
            "type": "event_tree",
            "id": et_id,
            "initiating_event": {
                "id": ie.id,
                "frequency_per_year": ie_freq,
            },
            "sequences": results.iter().map(|r| json!({
                "id": r.id,
                "frequency_per_year": r.freq,
                "end_state": r.end_state,
                "transfer": r.transfer,
                "transfer_path": r.transfer_path.as_ref().map(|hops| hops.iter()
                    .map(|(t, s)| json!({"event_tree": t, "sequence": s}))
                    .collect::<Vec<_>>()),
                "followed": r.followed.map(|(sum, ov)| json!({
                    "sum_probability": sum,
                    "probability": r.p_seq,
                    "per_sequence_house_overrides": ov,
                })),
                "cut_sets": r.cut_sets.iter().map(|(f, names)| json!({
                    "frequency_per_year": f, "events": names,
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "metrics": metric_totals.iter().map(|(id, label, v)| json!({
                "id": id, "label": label, "value_per_year": v,
            })).collect::<Vec<_>>(),
            "partition": {
                "sum_probability": partition_sum,
                "per_sequence_house_overrides": house_overrides,
            },
            "basic_event_probabilities": be_probabilities_json(&model),
        });
        for (seq, r) in out["sequences"].as_array_mut().unwrap().iter_mut().zip(&results) {
            if let Some(pr) = &r.primes {
                seq["prime_implicants"] = json!(pr.iter().map(|(f, pos, neg)| json!({
                    "frequency_per_year": f, "events": pos, "negated": neg,
                })).collect::<Vec<_>>());
            }
        }
        if let Some(k) = cut_opts.order_limit {
            out["order_limit"] = json!(k);
        }
        if !prob_only {
            for (mi, (m, (f, rows))) in out["metrics"].as_array_mut().unwrap()
                .iter_mut().zip(&metric_imp).enumerate()
            {
                m["importance"] = importance_json(*f, rows, &model.be_prob);
                if let Some(iu) = imp_unc.get(mi) {
                    let fdraws = &metric_draws[mi];
                    for row in m["importance"].as_array_mut().unwrap() {
                        let ev = row["event"].as_str().unwrap().to_string();
                        if let Some(e) = iu.events.iter().position(|(n, _)| *n == ev) {
                            row["uncertainty"] = importance_unc_json(
                                fdraws, &iu.f1[e], &iu.f0[e]);
                            if mc.as_ref().map_or(false, |m| m.keep || m.importance_events.is_some()) {
                                row["uncertainty"]["draws_if_true"] = json!(iu.f1[e]);
                                row["uncertainty"]["draws_if_false"] = json!(iu.f0[e]);
                            }
                        }
                    }
                    m["importance_uncertainty_events"] = json!(iu.events.len());
                }
            }
            out["end_states"] = json!(end_state_imp.iter().map(|(es, f, rows)| json!({
                "id": es,
                "frequency_per_year": f,
                "importance": importance_json(*f, rows, &model.be_prob),
            })).collect::<Vec<_>>());
        }
        if let (Some(mc), Some(sampler)) = (mc.as_ref(), &sampler_opt) {
            for (j, seq) in out["sequences"].as_array_mut().unwrap()
                .iter_mut().enumerate()
            {
                let mut u = Summary::of(&seq_draws[j]).to_json();
                if mc.keep {
                    u["draws"] = json!(seq_draws[j]);
                }
                seq["uncertainty"] = u;
            }
            // Metric draws are always emitted: summing them iteration by
            // iteration across event-tree runs (same seed and N) gives the
            // model-wide metric distribution (ci/quantify.py).
            for (k, m) in out["metrics"].as_array_mut().unwrap()
                .iter_mut().enumerate()
            {
                let mut u = Summary::of(&metric_draws[k]).to_json();
                u["draws"] = json!(metric_draws[k]);
                m["uncertainty"] = u;
            }
            let mut u = json!({
                "samples": mc.samples,
                "seed": mc.seed,
                "sampling": sampling_note(mc.sampling),
                "method": mc.sampling.name(),
                "clamped_probabilities": sampler.clamped,
                "quantities": quantities_json(sampler),
            });
            if mc.keep {
                u["initiating_event_draws"] = json!(ie_draws);
            }
            out["uncertainty"] = u;
        }
        // printed by the caller (one tree, or several as one object: FR-44)
        return Ok(Some(out));
    }

    println!(
        "event tree      : {et_id}  (IE {} @ {:.3e} /yr)",
        ie.id, ie_freq
    );
    for r in &results {
        if !r.cut_sets.is_empty() {
            println!("  {} dominant cut sets (failure logic):", r.id);
            for (f, names) in r.cut_sets.iter().take(5) {
                println!("      {:>10.3e} /yr  {{{}}}", f, names.join(", "));
            }
        }
        if let Some(pr) = &r.primes {
            println!("  {} dominant prime implicants (non-coherent failure logic): {} listed",
                     r.id, pr.len());
            for (f, pos, neg) in pr.iter().take(5) {
                let lits: Vec<String> = pos.iter().cloned()
                    .chain(neg.iter().map(|n| format!("¬{n}"))).collect();
                println!("      {:>10.3e} /yr  {{{}}}", f, lits.join(", "));
            }
        }
    }
    println!("sequences:");
    for r in &results {
        let note = match (&r.transfer, r.followed) {
            (Some(t), Some(_)) => format!("  [transfer to {t}: followed below]"),
            (Some(t), None) => format!("  [transfer to {t}: not in model, not followed]"),
            _ => String::new(),
        };
        let indent = if r.transfer_path.is_some() { "    " } else { "  " };
        println!(
            "{indent}{:<14} {:>12.4e} /yr  -> {}{note}",
            r.id, r.freq, r.end_state
        );
    }
    println!(
        "partition: sum of sequence probabilities = {partition_sum:.15}{}",
        if house_overrides { "  (per-sequence house overrides: need not be 1)" } else { "" }
    );
    for (k, (id, label, v)) in metric_totals.iter().enumerate() {
        println!("{id} ({label}) : {v:.4e} /yr");
        if let Some(d) = metric_draws.get(k) {
            let sm = Summary::of(d);
            println!(
                "    uncertainty: mean {:.4e}  5% {:.4e}  median {:.4e}  95% {:.4e} /yr",
                sm.mean, sm.p05, sm.p50, sm.p95
            );
        }
        if let Some((f, rows)) = metric_imp.get(k) {
            const TOP: usize = 10;
            println!("    importance (BDD-exact over this tree's sequences, \
                      top {} of {} by Fussell-Vesely):", TOP.min(rows.len()),
                     rows.len());
            println!("      {:>10} {:>10} {:>10} {:>12}  event",
                     "FV", "RAW", "RRW", "Birnbaum/yr");
            for r in rank_by_fv(*f, rows).into_iter().take(TOP) {
                let (b, fv, raw, rrw) = measures(*f, r.f_true, r.f_false);
                println!("      {} {} {} {:>12.4e}  {}", opt_fmt(fv, 10),
                         opt_fmt(raw, 10), opt_fmt(rrw, 10), b, r.event);
            }
        }
        if let Some(iu) = imp_unc.get(k) {
            println!("    importance under uncertainty (Fussell-Vesely mean [5%, 95%], \
                      RAW mean [5%, 95%]):");
            for (e, (name, _)) in iu.events.iter().enumerate() {
                let u = importance_unc_json(&metric_draws[k], &iu.f1[e], &iu.f0[e]);
                let band = |key: &str| match &u[key] {
                    serde_json::Value::Null => "undefined".to_string(),
                    s => format!("{:.4} [{:.4}, {:.4}]", s["mean"].as_f64().unwrap(),
                                 s["p05"].as_f64().unwrap(), s["p95"].as_f64().unwrap()),
                };
                println!("      FV {:<28} RAW {:<28} {name}", band("fussell_vesely"), band("raw"));
            }
        }
    }
    if let (Some(mc), Some(sampler)) = (mc, &sampler_opt) {
        println!(
            "uncertainty: {} samples, seed {}, {} uncertain quantities, {} clamped",
            mc.samples, mc.seed, sampler.quantities().len(), sampler.clamped
        );
    }
    let n_followed = results.iter().filter(|r| r.followed.is_some()).count();
    let n_unfollowed = results.iter()
        .filter(|r| r.transfer.is_some() && r.followed.is_none()).count();
    if n_followed > 0 {
        println!(
            "note: {n_followed} transfer(s) followed; the metrics count their \
             expansions (indented), not the transfer rows"
        );
    }
    if n_unfollowed > 0 {
        println!(
            "note: {n_unfollowed} transfer(s) to event trees not in this model \
             are not followed and not included in the metrics above"
        );
    }
    Ok(None)
}

#[cfg(test)]
mod bound_tests {
    use super::*;

    /// P(∪ C_i) by enumerating every state of `n` independent events.
    fn union_exact(cuts: &[Vec<u32>], p: &[f64], n: usize) -> f64 {
        (0..1u32 << n).map(|st| {
            let w: f64 = (0..n).map(|i| if st >> i & 1 == 1 { p[i] } else { 1.0 - p[i] })
                .product();
            if cuts.iter().any(|c| c.iter().all(|&v| st >> v & 1 == 1)) { w } else { 0.0 }
        }).sum()
    }

    /// Hand-computed: C = {0,1}, {1,2}, {3}; p = .1, .2, .3, .4.
    /// Pairs: {0,1,2} .006, {0,1,3} .008, {1,2,3} .024: Σ = .038;
    /// Σ P(C_i) = .02 + .06 + .4 = .48: Bonferroni .442. Exact: 1 − .6 ×
    /// (1 − P({0,1} ∪ {1,2})) with P({0,1} ∪ {1,2}) = .2 × (1 − .9 × .7)
    /// = .074, so .4 + .6 × .074 = .4444; MCUB 1 − .98 × .94 × .6 = .44728.
    #[test]
    fn bonferroni_and_min_cut_hand_computed() {
        let cuts = vec![vec![0, 1], vec![1, 2], vec![3]];
        let p = [0.1, 0.2, 0.3, 0.4];
        let close = |x: f64, y: f64| (x - y).abs() <= 1e-15;
        assert!(close(pair_sum(&cuts, &p), 0.038));
        assert!(close(pair_sum_indexed(&cuts, &p), 0.038));
        // {0,1} and {1,2} share event 1: one merge
        assert_eq!(pair_work(&cuts, 4), 1.0);
        assert!(close(bonferroni_lower(&cuts, &p), 0.442));
        assert!(close(union_exact(&cuts, &p, 4), 0.4444));
        assert!(close(min_cut_upper(&[0.02, 0.06, 0.4]), 0.44728));
    }

    /// V&V D-38: at small probabilities the min-cut bound is accurate to a
    /// few ulps and never above the rare-event sum. Ten cut sets of 1e-10:
    /// 1 − (1 − 1e-10)^10 = 1e-9 − 45e-20 + ...; the direct form 1 − Π
    /// is off by about 1e-16, i.e. 1e-7 relative.
    #[test]
    fn min_cut_bound_is_accurate_at_small_probabilities() {
        let probs = [1e-10; 10];
        let want = 1e-9 - 45.0 * 1e-20 + 120.0 * 1e-30;
        let got = min_cut_upper(&probs);
        assert!((got - want).abs() <= 1e-15 * want, "{got} vs {want}");
        assert!(got <= probs.iter().sum::<f64>());
        let direct = 1.0 - probs.iter().fold(1.0, |a, &q| a * (1.0 - q));
        assert!((direct - want).abs() > 1e-12 * want, "the direct form is the inaccurate one");
        // a family whose union is known exactly: disjoint singletons, P(∪) =
        // 1 − Π(1 − p) itself; the bound is exact there, to a few ulps
        let p: Vec<f64> = (1..=8).map(|i| i as f64 * 1e-11).collect();
        let cuts: Vec<Vec<u32>> = (0..8).map(|i| vec![i]).collect();
        let exact = -p.iter().map(|&q| (-q).ln_1p()).sum::<f64>().exp_m1();
        assert!((min_cut_upper(&p) - exact).abs() <= 4.0 * f64::EPSILON * exact);
        assert!(bonferroni_lower(&cuts, &p) <= exact * (1.0 + 4.0 * f64::EPSILON));
    }

    /// Bonferroni <= exact union <= min-cut upper bound on random families
    /// (deterministic generator), equal for a single cut set.
    #[test]
    fn bonferroni_and_min_cut_bracket_the_union() {
        let mut s: u64 = 20260708;
        let mut next = |m: u64| { s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                                  (s >> 33) % m };
        for _ in 0..500 {
            let n = 1 + next(10) as usize;
            let p: Vec<f64> = (0..n).map(|_| (1 + next(999)) as f64 / 1000.0).collect();
            let m = 1 + next(8) as usize;
            let mut cuts: Vec<Vec<u32>> = (0..m).map(|_| {
                let mut c: Vec<u32> = (0..1 + next(3)).map(|_| next(n as u64) as u32).collect();
                c.sort_unstable();
                c.dedup();
                c
            }).collect();
            cuts.sort();
            cuts.dedup();
            let exact = union_exact(&cuts, &p, n);
            let probs: Vec<f64> = cuts.iter()
                .map(|c| c.iter().fold(1.0, |a, &v| a * p[v as usize])).collect();
            let (lo, up) = (bonferroni_lower(&cuts, &p), min_cut_upper(&probs));
            // FR-58: the indexed pair sum is the pair-by-pair one
            let (dense, indexed) = (pair_sum(&cuts, &p), pair_sum_indexed(&cuts, &p));
            assert!((dense - indexed).abs() <= 1e-12 * dense.max(1e-300),
                    "pair sums {dense} vs {indexed}: {cuts:?} {p:?}");
            let work = pair_work(&cuts, n);
            assert!(work <= (cuts.len() * cuts.len() * 3) as f64);
            assert!(lo <= exact + 1e-12, "Bonferroni {lo} > exact {exact}: {cuts:?} {p:?}");
            assert!(exact <= up + 1e-12, "exact {exact} > min-cut bound {up}: {cuts:?} {p:?}");
            if cuts.len() == 1 {
                assert!((lo - exact).abs() <= 1e-12 && (up - exact).abs() <= 1e-12);
            }
        }
    }
}

#[cfg(test)]
mod importance_tests {
    use super::*;

    /// Hand-computed consequence importance with a shared event and a
    /// success branch. FE1 top = A, FE2 top = A OR B; IE 1e-3 /yr;
    /// P(A) = 0.1, P(B) = 0.2.
    ///   S1: FE1 success, FE2 failure -> ¬A ∧ (A ∨ B) = ¬A ∧ B    (CD)
    ///   S2: FE1 failure, FE2 bypassed -> A                       (CD)
    /// F(CD) = f·(a + (1−a)b) = 2.8e-4; F(A=1) = f = 1e-3,
    /// F(A=0) = f·b = 2e-4; F(B=1) = f·(a + 1 − a) = 1e-3, F(B=0) = f·a =
    /// 1e-4. S2 does not depend on B, so it enters F(B=·) unchanged.
    /// The minimal-cut-set FV of A would be 0.1/0.28 = 0.357 (cut sets {B}
    /// from S1, {A} from S2); the exact value is 1 − 0.2/0.28 = 0.2857,
    /// because the success branch ¬A in S1 is accounted for.
    #[test]
    fn consequence_importance_hand_computed() {
        let mut bdd = Bdd::new();
        let a = bdd.variable(0);
        let b = bdd.variable(1);
        let fe2 = bdd.or(a, b);
        let na = bdd.not(a);
        let s1 = bdd.and(na, fe2);
        let s2 = a;
        let names = vec!["BE-A".to_string(), "BE-B".to_string()];
        let p = vec![0.1, 0.2];
        let ie = 1e-3;
        let cof = |root: u32| sequence_cofactors(&bdd.prob_plan(root), &p, &names, true);
        let (c1, c2) = (cof(s1), cof(s2));
        assert_eq!(c2.len(), 1, "S2 depends on A only");
        let f1 = ie * bdd.probability(s1, &p);
        let f2 = ie * bdd.probability(s2, &p);
        let (f, rows) = group_importance(ie, &[(f1, &c1), (f2, &c2)]);
        let close = |x: f64, y: f64| (x - y).abs() <= 1e-15 * y.abs();
        assert!(close(f, 2.8e-4));
        assert_eq!(rows.len(), 2);
        let (ra, rb) = (&rows[0], &rows[1]);
        assert_eq!((ra.event.as_str(), rb.event.as_str()), ("BE-A", "BE-B"));
        assert!(close(ra.f_true, 1e-3) && close(ra.f_false, 2e-4));
        assert!(close(rb.f_true, 1e-3) && close(rb.f_false, 1e-4));

        let (bi, fv, raw, rrw) = measures(f, ra.f_true, ra.f_false);
        assert!(close(bi, 8e-4));
        assert!(close(fv.unwrap(), 1.0 - 0.2 / 0.28));
        assert!(close(raw.unwrap(), 1.0 / 0.28));
        assert!(close(rrw.unwrap(), 1.4));
        let (bi, fv, _, rrw) = measures(f, rb.f_true, rb.f_false);
        assert!(close(bi, 9e-4));
        assert!(close(fv.unwrap(), 1.0 - 0.1 / 0.28));
        assert!(close(rrw.unwrap(), 2.8));
        // Ranking: B (FV 0.643) before A (FV 0.286).
        let ranked: Vec<&str> = rank_by_fv(f, &rows).iter()
            .map(|r| r.event.as_str()).collect();
        assert_eq!(ranked, ["BE-B", "BE-A"]);
    }

    /// Degenerate denominators are reported as undefined, never as a
    /// number: F = 0 (FV, RAW undefined) and F(x=0) = 0 (RRW infinite).
    #[test]
    fn importance_undefined_ratios() {
        assert_eq!(measures(0.0, 1e-3, 0.0), (1e-3, None, None, None));
        let (_, fv, raw, rrw) = measures(1e-4, 1e-3, 0.0);
        assert_eq!((fv, rrw), (Some(1.0), None));
        assert!((raw.unwrap() - 10.0).abs() < 1e-14);
    }
}
