//! Opt-in static ownership and lifetime analyzer (M1/M2: `StrBuf`).
//!
//! Read-only pass executed on demand via `llirc inspect --ownership`.
//! Never modifies generated C, runtime checks, or capability defaults.
//! Reports definite vs possible findings separately and preserves compatibility
//! with existing schema-v1 `inspect --memory` output.

use std::collections::{BTreeMap, BTreeSet};

use llir_syntax::ast::{Expr, Opcode, Program};
use llir_syntax::parser::SpanNode;

use crate::json_escape;

const MAX_LOOP_ITERS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ResourceState {
    Live,
    Released,
    MaybeReleased,
    Escaped,
    Returned,
}

impl ResourceState {
    fn join(self, other: Self) -> Self {
        use ResourceState::*;
        if self == other {
            return self;
        }
        match (self, other) {
            (Escaped, _) | (_, Escaped) => Escaped,
            (Live, Released)
            | (Released, Live)
            | (MaybeReleased, Live)
            | (Live, MaybeReleased)
            | (MaybeReleased, Released)
            | (Released, MaybeReleased) => MaybeReleased,
            (Returned, x) | (x, Returned) => match x {
                Live | MaybeReleased => MaybeReleased,
                Released => Released,
                Escaped => Escaped,
                Returned => Returned,
            },
            _ => MaybeReleased,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnershipFinding {
    pub code: &'static str,
    pub severity: &'static str,
    pub family: &'static str,
    pub certainty: &'static str,
    pub scope: String,
    pub resource_id: String,
    pub line: Option<usize>,
    pub message: String,
    pub next_action: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnershipReport {
    pub findings: Vec<OwnershipFinding>,
    pub coverage_incomplete: bool,
}

impl OwnershipReport {
    pub fn to_json(&self) -> String {
        let items: Vec<String> = self
            .findings
            .iter()
            .map(|f| {
                let line_json = f
                    .line
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "null".to_string());
                format!(
                    "{{\"code\":\"{}\",\"severity\":\"{}\",\"family\":\"{}\",\"certainty\":\"{}\",\"scope\":\"{}\",\"resource\":\"{}\",\"line\":{},\"message\":\"{}\",\"next_action\":\"{}\"}}",
                    f.code,
                    f.severity,
                    f.family,
                    f.certainty,
                    json_escape(&f.scope),
                    json_escape(&f.resource_id),
                    line_json,
                    json_escape(&f.message),
                    json_escape(f.next_action),
                )
            })
            .collect();
        format!(
            "{{\"schema_version\":1,\"mode\":\"ownership\",\"family\":\"strbuf\",\"coverage_incomplete\":{},\"note\":\"Advisory static analysis only; not a formal proof and never modifies runtime checks.\",\"findings\":[{}]}}",
            self.coverage_incomplete,
            items.join(","),
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct AbstractState {
    bindings: BTreeMap<String, BTreeSet<usize>>,
    resources: BTreeMap<usize, ResourceState>,
    /// Line where each abstract resource was acquired (best effort).
    acq_lines: BTreeMap<usize, Option<usize>>,
    terminated: bool,
}

impl AbstractState {
    fn new() -> Self {
        Self {
            bindings: BTreeMap::new(),
            resources: BTreeMap::new(),
            acq_lines: BTreeMap::new(),
            terminated: false,
        }
    }

    fn join(&self, other: &Self) -> Self {
        if self.terminated && !other.terminated {
            return other.clone();
        }
        if other.terminated && !self.terminated {
            return self.clone();
        }
        let mut bindings = self.bindings.clone();
        for (k, v) in &other.bindings {
            bindings
                .entry(k.clone())
                .or_default()
                .extend(v.iter().copied());
        }
        let mut resources = self.resources.clone();
        for (id, st) in &other.resources {
            resources
                .entry(*id)
                .and_modify(|cur| *cur = cur.join(*st))
                .or_insert(*st);
        }
        let mut acq_lines = self.acq_lines.clone();
        for (id, ln) in &other.acq_lines {
            acq_lines.entry(*id).or_insert(*ln);
        }
        Self {
            bindings,
            resources,
            acq_lines,
            terminated: self.terminated && other.terminated,
        }
    }
}

struct Analyzer {
    scope: String,
    next_id: usize,
    findings: Vec<OwnershipFinding>,
    coverage_incomplete: bool,
    emitted: BTreeSet<(String, String, String, Option<usize>)>,
    loop_depth: usize,
    iter_alloc_idx: usize,
    loop_alloc_ids: BTreeMap<(usize, usize), usize>,
}

impl Analyzer {
    fn new(scope: String) -> Self {
        Self {
            scope,
            next_id: 0,
            findings: Vec::new(),
            coverage_incomplete: false,
            emitted: BTreeSet::new(),
            loop_depth: 0,
            iter_alloc_idx: 0,
            loop_alloc_ids: BTreeMap::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_finding(
        &mut self,
        code: &'static str,
        severity: &'static str,
        certainty: &'static str,
        rid: usize,
        line: Option<usize>,
        message: String,
        next_action: &'static str,
    ) {
        let resource_id = format!("sb{rid}");
        let key = (
            code.to_string(),
            self.scope.clone(),
            resource_id.clone(),
            line,
        );
        if self.emitted.insert(key) {
            self.findings.push(OwnershipFinding {
                code,
                severity,
                family: "strbuf",
                certainty,
                scope: self.scope.clone(),
                resource_id,
                line,
                message,
                next_action,
            });
        }
    }

    fn alloc_strbuf(&mut self, state: &mut AbstractState, line: Option<usize>) -> BTreeSet<usize> {
        let id = if self.loop_depth > 0 {
            let key = (self.loop_depth, self.iter_alloc_idx);
            self.iter_alloc_idx += 1;
            if let Some(&existing) = self.loop_alloc_ids.get(&key) {
                existing
            } else {
                let fresh = self.next_id;
                self.next_id += 1;
                self.loop_alloc_ids.insert(key, fresh);
                fresh
            }
        } else {
            let fresh = self.next_id;
            self.next_id += 1;
            fresh
        };
        state.resources.insert(id, ResourceState::Live);
        state.acq_lines.insert(id, line);
        let mut s = BTreeSet::new();
        s.insert(id);
        s
    }

    fn handle_state_set(
        state: &AbstractState,
        ids: &BTreeSet<usize>,
    ) -> Vec<(usize, ResourceState)> {
        ids.iter()
            .filter_map(|id| state.resources.get(id).copied().map(|st| (*id, st)))
            .collect()
    }

    fn check_use(
        &mut self,
        state: &AbstractState,
        handle_expr: &Expr,
        op_name: &str,
        line: Option<usize>,
    ) {
        let Expr::Ident(name) = handle_expr else {
            return;
        };
        let Some(ids) = state.bindings.get(name) else {
            return;
        };
        let states = Self::handle_state_set(state, ids);
        let unique = states.len() == 1;
        for (id, st) in states {
            match st {
                ResourceState::Released => {
                    let certainty = if unique { "definite" } else { "possible" };
                    let severity = if unique { "error" } else { "warning" };
                    self.push_finding(
                        "E_OWN_USE_AFTER_FREE",
                        severity,
                        certainty,
                        id,
                        line,
                        format!("{op_name} uses StrBuf handle '{name}' after SBFree"),
                        "Avoid using a StrBuf handle after SBFree; copy its text with SBStr before freeing.",
                    );
                }
                ResourceState::MaybeReleased => {
                    self.push_finding(
                        "E_OWN_USE_AFTER_FREE",
                        "warning",
                        "possible",
                        id,
                        line,
                        format!("{op_name} may use StrBuf handle '{name}' after SBFree on some path"),
                        "Ensure all control-flow paths leave the StrBuf live before calling SBStr/SBPush/SBLen.",
                    );
                }
                _ => {}
            }
        }
    }

    fn eval_expr(
        &mut self,
        expr: &Expr,
        state: &mut AbstractState,
        line: Option<usize>,
    ) -> BTreeSet<usize> {
        if state.terminated {
            return BTreeSet::new();
        }
        match expr {
            Expr::Ident(name) => state.bindings.get(name).cloned().unwrap_or_default(),
            Expr::Atom(_) => BTreeSet::new(),
            Expr::List(items) => {
                let Some(head) = items.first() else {
                    return BTreeSet::new();
                };
                match head {
                    Expr::Atom(Opcode::SBNew) => self.alloc_strbuf(state, line),
                    Expr::Atom(Opcode::SBFree) => {
                        if let Some(arg) = items.get(1) {
                            let ids = self.eval_expr(arg, state, line);
                            let states = Self::handle_state_set(state, &ids);
                            let unique = states.len() == 1;
                            for (id, st) in states {
                                match st {
                                    ResourceState::Released => {
                                        let certainty =
                                            if unique { "definite" } else { "possible" };
                                        let severity = if unique { "error" } else { "warning" };
                                        self.push_finding(
                                            "E_OWN_DOUBLE_FREE",
                                            severity,
                                            certainty,
                                            id,
                                            line,
                                            "StrBuf handle is passed to SBFree more than once".to_string(),
                                            "Release each acquired StrBuf handle at most once per ownership path.",
                                        );
                                    }
                                    ResourceState::MaybeReleased => {
                                        self.push_finding(
                                            "E_OWN_DOUBLE_FREE",
                                            "warning",
                                            "possible",
                                            id,
                                            line,
                                            "StrBuf handle may already have been passed to SBFree on an earlier path".to_string(),
                                            "Check branch/loop release paths so each handle is freed once.",
                                        );
                                    }
                                    ResourceState::Live => {
                                        if unique {
                                            state.resources.insert(id, ResourceState::Released);
                                        } else {
                                            state
                                                .resources
                                                .insert(id, ResourceState::MaybeReleased);
                                        }
                                    }
                                    ResourceState::Escaped | ResourceState::Returned => {}
                                }
                            }
                        }
                        BTreeSet::new()
                    }
                    Expr::Atom(Opcode::SBPush) => {
                        if let Some(h) = items.get(1) {
                            self.check_use(state, h, "SBPush", line);
                        }
                        for arg in items.iter().skip(2) {
                            self.eval_expr(arg, state, line);
                        }
                        BTreeSet::new()
                    }
                    Expr::Atom(Opcode::SBStr) => {
                        if let Some(h) = items.get(1) {
                            self.check_use(state, h, "SBStr", line);
                        }
                        // SBStr returns a copied Str, never an alias to the StrBuf handle.
                        BTreeSet::new()
                    }
                    Expr::Atom(Opcode::SBLen) => {
                        if let Some(h) = items.get(1) {
                            self.check_use(state, h, "SBLen", line);
                        }
                        BTreeSet::new()
                    }
                    Expr::Atom(Opcode::Set) => {
                        if let (Some(Expr::Ident(var)), Some(rhs)) = (items.get(1), items.get(2)) {
                            let rhs_ids = self.eval_expr(rhs, state, line);
                            if rhs_ids.is_empty() {
                                state.bindings.remove(var);
                            } else {
                                state.bindings.insert(var.clone(), rhs_ids);
                            }
                        }
                        BTreeSet::new()
                    }
                    Expr::Atom(Opcode::Ret) => {
                        if let Some(val) = items.get(1) {
                            let ids = self.eval_expr(val, state, line);
                            for id in ids {
                                if matches!(state.resources.get(&id), Some(ResourceState::Live)) {
                                    state.resources.insert(id, ResourceState::Returned);
                                }
                            }
                        }
                        state.terminated = true;
                        BTreeSet::new()
                    }
                    Expr::Atom(Opcode::Do) => {
                        let mut last = BTreeSet::new();
                        for sub in items.iter().skip(1) {
                            last = self.eval_expr(sub, state, line);
                            if state.terminated {
                                break;
                            }
                        }
                        last
                    }
                    Expr::Atom(Opcode::If) => {
                        if let Some(cond) = items.get(1) {
                            self.eval_expr(cond, state, line);
                        }
                        let mut then_state = state.clone();
                        let mut else_state = state.clone();
                        if let Some(t) = items.get(2) {
                            self.eval_expr(t, &mut then_state, line);
                        }
                        if let Some(e) = items.get(3) {
                            self.eval_expr(e, &mut else_state, line);
                        }
                        *state = then_state.join(&else_state);
                        BTreeSet::new()
                    }
                    Expr::Atom(Opcode::While) => {
                        let Some(cond) = items.get(1) else {
                            return BTreeSet::new();
                        };
                        let body = items.get(2);
                        let mut loop_in = state.clone();
                        let mut converged = false;
                        self.loop_depth += 1;
                        for _ in 0..MAX_LOOP_ITERS {
                            self.iter_alloc_idx = 0;
                            let prev = loop_in.clone();
                            let mut iter_state = loop_in.clone();
                            self.eval_expr(cond, &mut iter_state, line);
                            if let Some(b) = body {
                                self.eval_expr(b, &mut iter_state, line);
                            }
                            let joined = loop_in.join(&iter_state);
                            if joined == prev {
                                converged = true;
                                loop_in = joined;
                                break;
                            }
                            loop_in = joined;
                        }
                        self.loop_depth -= 1;
                        if !converged {
                            self.coverage_incomplete = true;
                        }
                        *state = loop_in;
                        BTreeSet::new()
                    }
                    Expr::Atom(Opcode::Call) => {
                        // Conservative: any StrBuf handle passed to another function is marked Escaped.
                        for arg in items.iter().skip(2) {
                            let ids = self.eval_expr(arg, state, line);
                            for id in ids {
                                if matches!(
                                    state.resources.get(&id),
                                    Some(ResourceState::Live | ResourceState::MaybeReleased)
                                ) {
                                    state.resources.insert(id, ResourceState::Escaped);
                                }
                            }
                        }
                        BTreeSet::new()
                    }
                    Expr::Atom(Opcode::Fn) => BTreeSet::new(),
                    _ => {
                        for sub in items.iter().skip(1) {
                            self.eval_expr(sub, state, line);
                        }
                        BTreeSet::new()
                    }
                }
            }
        }
    }

    fn finalize_leaks(&mut self, state: &AbstractState) {
        if self.coverage_incomplete {
            return;
        }
        for (&id, &st) in &state.resources {
            if st == ResourceState::Live {
                let line = state.acq_lines.get(&id).copied().flatten();
                self.push_finding(
                    "E_OWN_LEAK",
                    "warning",
                    "possible",
                    id,
                    line,
                    "StrBuf handle acquired here may never be released on all paths".to_string(),
                    "Call (SBFree handle) before leaving scope or return the handle to transfer ownership.",
                );
            }
        }
    }
}

/// Run the opt-in M1/M2 `StrBuf` ownership analysis across top-level code and each function.
pub fn analyze_strbuf_ownership(program: &Program, spans: Option<&[SpanNode]>) -> OwnershipReport {
    let mut all_findings = Vec::new();
    let mut coverage_incomplete = false;

    // 1. Top-level pass
    let mut top = Analyzer::new("top_level".to_string());
    let mut top_state = AbstractState::new();
    for (idx, expr) in program.exprs.iter().enumerate() {
        let line = spans.and_then(|s| s.get(idx)).map(|n| n.span().line);
        top.eval_expr(expr, &mut top_state, line);
    }
    top.finalize_leaks(&top_state);
    coverage_incomplete |= top.coverage_incomplete;
    all_findings.extend(top.findings);

    // 2. Per-function pass
    for (idx, expr) in program.exprs.iter().enumerate() {
        let Expr::List(items) = expr else {
            continue;
        };
        let (Some(Expr::Atom(Opcode::Fn)), Some(Expr::Ident(fname))) =
            (items.first(), items.get(1))
        else {
            continue;
        };
        let fn_line = spans.and_then(|s| s.get(idx)).map(|n| n.span().line);
        let mut fa = Analyzer::new(fname.clone());
        let mut fstate = AbstractState::new();
        for body_expr in items.iter().skip(3) {
            fa.eval_expr(body_expr, &mut fstate, fn_line);
        }
        fa.finalize_leaks(&fstate);
        coverage_incomplete |= fa.coverage_incomplete;
        all_findings.extend(fa.findings);
    }

    OwnershipReport {
        findings: all_findings,
        coverage_incomplete,
    }
}
