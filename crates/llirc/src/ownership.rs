//! Opt-in static ownership and lifetime analyzer (M1–M3).
//!
//! Covers `StrBuf`, `Mutex`, `Channel`, and `FFI` handle protocols.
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
pub enum HandleFamily {
    StrBuf,
    Mutex,
    Channel,
    Ffi,
}

impl HandleFamily {
    pub fn as_str(self) -> &'static str {
        match self {
            HandleFamily::StrBuf => "strbuf",
            HandleFamily::Mutex => "mutex",
            HandleFamily::Channel => "channel",
            HandleFamily::Ffi => "ffi",
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            HandleFamily::StrBuf => "sb",
            HandleFamily::Mutex => "mx",
            HandleFamily::Channel => "ch",
            HandleFamily::Ffi => "ff",
        }
    }

    fn release_op(self) -> &'static str {
        match self {
            HandleFamily::StrBuf => "SBFree",
            HandleFamily::Mutex => "MutexDrop",
            HandleFamily::Channel => "ChanDrop",
            HandleFamily::Ffi => "FFIClose",
        }
    }
}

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
            "{{\"schema_version\":1,\"mode\":\"ownership\",\"family\":\"all\",\"coverage_incomplete\":{},\"note\":\"Advisory static analysis only; not a formal proof and never modifies runtime checks.\",\"findings\":[{}]}}",
            self.coverage_incomplete,
            items.join(","),
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct AbstractState {
    bindings: BTreeMap<String, BTreeSet<usize>>,
    /// Maps an FFI symbol binding name to the parent library resource ID(s) it borrows from.
    sym_parent_libs: BTreeMap<String, BTreeSet<usize>>,
    resources: BTreeMap<usize, (HandleFamily, ResourceState)>,
    terminated: bool,
}

impl AbstractState {
    fn new() -> Self {
        Self {
            bindings: BTreeMap::new(),
            sym_parent_libs: BTreeMap::new(),
            resources: BTreeMap::new(),
            terminated: false,
        }
    }

    fn join_in_place(&mut self, other: Self) {
        if self.terminated && !other.terminated {
            *self = other;
            return;
        }
        if other.terminated && !self.terminated {
            return;
        }
        for (k, v) in other.bindings {
            match self.bindings.entry(k) {
                std::collections::btree_map::Entry::Vacant(e) => {
                    e.insert(v);
                }
                std::collections::btree_map::Entry::Occupied(mut e) => {
                    e.get_mut().extend(v);
                }
            }
        }
        for (k, v) in other.sym_parent_libs {
            match self.sym_parent_libs.entry(k) {
                std::collections::btree_map::Entry::Vacant(e) => {
                    e.insert(v);
                }
                std::collections::btree_map::Entry::Occupied(mut e) => {
                    e.get_mut().extend(v);
                }
            }
        }
        for (id, (fam, st)) in other.resources {
            self.resources
                .entry(id)
                .and_modify(|cur| cur.1 = cur.1.join(st))
                .or_insert((fam, st));
        }
        self.terminated = self.terminated && other.terminated;
    }

    fn join(&self, other: &Self) -> Self {
        if self.terminated && !other.terminated {
            return other.clone();
        }
        if other.terminated && !self.terminated {
            return self.clone();
        }
        let mut out = self.clone();
        out.join_in_place(other.clone());
        out
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct FnSummary {
    /// Parameter indices directly released in the callee body (non-recursive).
    released_params: BTreeMap<usize, HandleFamily>,
    /// Handle family returned by a newly allocated value, if unambiguous.
    returns_family: Option<HandleFamily>,
}

fn direct_alloc_family(expr: &Expr) -> Option<HandleFamily> {
    let Expr::List(items) = expr else {
        return None;
    };
    match items.first() {
        Some(Expr::Atom(Opcode::SBNew)) => Some(HandleFamily::StrBuf),
        Some(Expr::Atom(Opcode::MutexNew)) => Some(HandleFamily::Mutex),
        Some(Expr::Atom(Opcode::ChanNew)) => Some(HandleFamily::Channel),
        Some(Expr::Atom(Opcode::FFIOpen)) => Some(HandleFamily::Ffi),
        _ => None,
    }
}

fn direct_release_family(expr: &Expr) -> Option<(HandleFamily, &Expr)> {
    let Expr::List(items) = expr else {
        return None;
    };
    let arg = items.get(1)?;
    match items.first() {
        Some(Expr::Atom(Opcode::SBFree)) => Some((HandleFamily::StrBuf, arg)),
        Some(Expr::Atom(Opcode::MutexDrop)) => Some((HandleFamily::Mutex, arg)),
        Some(Expr::Atom(Opcode::ChanDrop)) => Some((HandleFamily::Channel, arg)),
        Some(Expr::Atom(Opcode::FFIClose)) => Some((HandleFamily::Ffi, arg)),
        _ => None,
    }
}

fn expr_calls_name(expr: &Expr, target: &str) -> bool {
    let Expr::List(items) = expr else {
        return false;
    };
    if let (Some(Expr::Atom(Opcode::Call)), Some(Expr::Ident(callee))) =
        (items.first(), items.get(1))
    {
        if callee == target {
            return true;
        }
    }
    items.iter().any(|sub| expr_calls_name(sub, target))
}

fn walk_summary(
    expr: &Expr,
    params: &BTreeMap<String, usize>,
    in_branch: bool,
    local_allocs: &mut BTreeMap<String, HandleFamily>,
    summary: &mut FnSummary,
) {
    let Expr::List(items) = expr else {
        return;
    };
    if let Some(Expr::Atom(Opcode::If | Opcode::While)) = items.first() {
        for sub in items.iter().skip(1) {
            walk_summary(sub, params, true, local_allocs, summary);
        }
        return;
    }
    if !in_branch {
        if let Some((fam, Expr::Ident(name))) = direct_release_family(expr) {
            if let Some(&idx) = params.get(name) {
                summary.released_params.insert(idx, fam);
            }
        }
    }
    if let (Some(Expr::Atom(Opcode::Set)), Some(Expr::Ident(var)), Some(rhs)) =
        (items.first(), items.get(1), items.get(2))
    {
        if let Some(fam) = direct_alloc_family(rhs) {
            local_allocs.insert(var.clone(), fam);
        }
    }
    if let (Some(Expr::Atom(Opcode::Ret)), Some(val)) = (items.first(), items.get(1)) {
        if let Some(fam) = direct_alloc_family(val) {
            summary.returns_family = Some(fam);
        } else if let Expr::Ident(var) = val {
            if let Some(&fam) = local_allocs.get(var) {
                summary.returns_family = Some(fam);
            }
        }
    }
    for sub in items.iter().skip(1) {
        walk_summary(sub, params, in_branch, local_allocs, summary);
    }
}

fn scan_fn_summary(fname: &str, params: &BTreeMap<String, usize>, body: &[Expr]) -> FnSummary {
    let mut summary = FnSummary::default();
    if body.iter().any(|e| expr_calls_name(e, fname)) {
        // Recursive functions stay conservative (no inferred consumption or return ownership).
        return summary;
    }
    let mut local_allocs: BTreeMap<String, HandleFamily> = BTreeMap::new();
    for expr in body {
        walk_summary(expr, params, false, &mut local_allocs, &mut summary);
    }
    summary
}

fn build_fn_summaries(program: &Program) -> BTreeMap<String, FnSummary> {
    let mut summaries = BTreeMap::new();
    for expr in &program.exprs {
        let Expr::List(items) = expr else {
            continue;
        };
        let (Some(Expr::Atom(Opcode::Fn)), Some(Expr::Ident(fname)), Some(Expr::List(param_list))) =
            (items.first(), items.get(1), items.get(2))
        else {
            continue;
        };
        let mut params = BTreeMap::new();
        for (idx, p) in param_list.iter().enumerate() {
            if let Expr::List(p_items) = p {
                if let Some(Expr::Ident(pname)) = p_items.first() {
                    params.insert(pname.clone(), idx);
                }
            }
        }
        let body = &items[3..];
        summaries.insert(fname.clone(), scan_fn_summary(fname, &params, body));
    }
    summaries
}

struct Analyzer<'a> {
    scope: String,
    summaries: &'a BTreeMap<String, FnSummary>,
    next_id: usize,
    acq_lines: BTreeMap<usize, Option<usize>>,
    findings: Vec<OwnershipFinding>,
    coverage_incomplete: bool,
    emitted: BTreeSet<(String, String, String, Option<usize>)>,
    loop_depth: usize,
    iter_alloc_idx: usize,
    loop_alloc_ids: BTreeMap<(usize, usize), usize>,
}

impl<'a> Analyzer<'a> {
    fn new(scope: String, summaries: &'a BTreeMap<String, FnSummary>) -> Self {
        Self {
            scope,
            summaries,
            next_id: 0,
            acq_lines: BTreeMap::new(),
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
        family: HandleFamily,
        certainty: &'static str,
        rid: usize,
        line: Option<usize>,
        message: String,
        next_action: &'static str,
    ) {
        let resource_id = format!("{}{rid}", family.prefix());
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
                family: family.as_str(),
                certainty,
                scope: self.scope.clone(),
                resource_id,
                line,
                message,
                next_action,
            });
        }
    }

    fn alloc_handle(
        &mut self,
        state: &mut AbstractState,
        family: HandleFamily,
        line: Option<usize>,
    ) -> BTreeSet<usize> {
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
        state.resources.insert(id, (family, ResourceState::Live));
        self.acq_lines.entry(id).or_insert(line);
        let mut s = BTreeSet::new();
        s.insert(id);
        s
    }

    fn handle_state_set(
        state: &AbstractState,
        ids: &BTreeSet<usize>,
    ) -> Vec<(usize, HandleFamily, ResourceState)> {
        ids.iter()
            .filter_map(|id| {
                state
                    .resources
                    .get(id)
                    .copied()
                    .map(|(fam, st)| (*id, fam, st))
            })
            .collect()
    }

    fn release_handle(
        &mut self,
        state: &mut AbstractState,
        arg: &Expr,
        expected_family: HandleFamily,
        line: Option<usize>,
    ) {
        let ids = self.eval_expr(arg, state, line);
        let states = Self::handle_state_set(state, &ids);
        let unique = states.len() == 1;
        let rel_op = expected_family.release_op();
        for (id, fam, st) in states {
            if fam != expected_family {
                continue;
            }
            match st {
                ResourceState::Released => {
                    let certainty = if unique { "definite" } else { "possible" };
                    let severity = if unique { "error" } else { "warning" };
                    self.push_finding(
                        "E_OWN_DOUBLE_FREE",
                        severity,
                        fam,
                        certainty,
                        id,
                        line,
                        format!(
                            "{} handle is passed to {rel_op} more than once",
                            fam.as_str()
                        ),
                        "Release each acquired handle at most once per ownership path.",
                    );
                }
                ResourceState::MaybeReleased => {
                    self.push_finding(
                        "E_OWN_DOUBLE_FREE",
                        "warning",
                        fam,
                        "possible",
                        id,
                        line,
                        format!(
                            "{} handle may already have been passed to {rel_op} on an earlier path",
                            fam.as_str()
                        ),
                        "Check branch/loop release paths so each handle is freed once.",
                    );
                }
                ResourceState::Live => {
                    let next = if unique {
                        ResourceState::Released
                    } else {
                        ResourceState::MaybeReleased
                    };
                    state.resources.insert(id, (fam, next));
                }
                ResourceState::Escaped | ResourceState::Returned => {}
            }
        }
    }

    fn check_use(
        &mut self,
        state: &AbstractState,
        handle_expr: &Expr,
        expected_family: HandleFamily,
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
        let rel_op = expected_family.release_op();
        for (id, fam, st) in states {
            if fam != expected_family {
                continue;
            }
            match st {
                ResourceState::Released => {
                    let certainty = if unique { "definite" } else { "possible" };
                    let severity = if unique { "error" } else { "warning" };
                    self.push_finding(
                        "E_OWN_USE_AFTER_FREE",
                        severity,
                        fam,
                        certainty,
                        id,
                        line,
                        format!(
                            "{op_name} uses {} handle '{name}' after {rel_op}",
                            fam.as_str()
                        ),
                        "Avoid using a handle after releasing it; keep the handle live until all uses complete.",
                    );
                }
                ResourceState::MaybeReleased => {
                    self.push_finding(
                        "E_OWN_USE_AFTER_FREE",
                        "warning",
                        fam,
                        "possible",
                        id,
                        line,
                        format!(
                            "{op_name} may use {} handle '{name}' after {rel_op} on some path",
                            fam.as_str()
                        ),
                        "Ensure all control-flow paths leave the handle live before using it.",
                    );
                }
                _ => {}
            }
        }
    }

    fn check_ffi_sym_call(
        &mut self,
        state: &AbstractState,
        sym_expr: &Expr,
        op_name: &str,
        line: Option<usize>,
    ) {
        let Expr::Ident(sym_name) = sym_expr else {
            return;
        };
        let Some(lib_ids) = state.sym_parent_libs.get(sym_name) else {
            return;
        };
        let states = Self::handle_state_set(state, lib_ids);
        let unique = states.len() == 1;
        for (id, fam, st) in states {
            if fam != HandleFamily::Ffi {
                continue;
            }
            match st {
                ResourceState::Released => {
                    let certainty = if unique { "definite" } else { "possible" };
                    let severity = if unique { "error" } else { "warning" };
                    self.push_finding(
                        "E_OWN_USE_AFTER_FREE",
                        severity,
                        HandleFamily::Ffi,
                        certainty,
                        id,
                        line,
                        format!(
                            "{op_name} invokes FFI symbol '{sym_name}' after parent library FFIClose"
                        ),
                        "Keep the parent FFI library handle open until all calls through its symbols complete.",
                    );
                }
                ResourceState::MaybeReleased => {
                    self.push_finding(
                        "E_OWN_USE_AFTER_FREE",
                        "warning",
                        HandleFamily::Ffi,
                        "possible",
                        id,
                        line,
                        format!(
                            "{op_name} may invoke FFI symbol '{sym_name}' after parent library FFIClose on some path"
                        ),
                        "Ensure all control-flow paths keep the parent FFI library open during symbol calls.",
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
                    Expr::Atom(Opcode::SBNew) => {
                        self.alloc_handle(state, HandleFamily::StrBuf, line)
                    }
                    Expr::Atom(Opcode::SBFree) => {
                        if let Some(arg) = items.get(1) {
                            self.release_handle(state, arg, HandleFamily::StrBuf, line);
                        }
                        BTreeSet::new()
                    }
                    Expr::Atom(Opcode::SBPush) => {
                        if let Some(h) = items.get(1) {
                            self.check_use(state, h, HandleFamily::StrBuf, "SBPush", line);
                        }
                        for arg in items.iter().skip(2) {
                            self.eval_expr(arg, state, line);
                        }
                        BTreeSet::new()
                    }
                    Expr::Atom(Opcode::SBStr) => {
                        if let Some(h) = items.get(1) {
                            self.check_use(state, h, HandleFamily::StrBuf, "SBStr", line);
                        }
                        // SBStr returns a copied Str, never an alias to the StrBuf handle.
                        BTreeSet::new()
                    }
                    Expr::Atom(Opcode::SBLen) => {
                        if let Some(h) = items.get(1) {
                            self.check_use(state, h, HandleFamily::StrBuf, "SBLen", line);
                        }
                        BTreeSet::new()
                    }
                    Expr::Atom(Opcode::MutexNew) => {
                        self.alloc_handle(state, HandleFamily::Mutex, line)
                    }
                    Expr::Atom(Opcode::MutexLock) => {
                        if let Some(h) = items.get(1) {
                            self.check_use(state, h, HandleFamily::Mutex, "MutexLock", line);
                        }
                        BTreeSet::new()
                    }
                    Expr::Atom(Opcode::MutexUnlock) => {
                        // MutexUnlock releases the lock guard, NOT the mutex handle itself.
                        if let Some(h) = items.get(1) {
                            self.check_use(state, h, HandleFamily::Mutex, "MutexUnlock", line);
                        }
                        BTreeSet::new()
                    }
                    Expr::Atom(Opcode::MutexDrop) => {
                        if let Some(arg) = items.get(1) {
                            self.release_handle(state, arg, HandleFamily::Mutex, line);
                        }
                        BTreeSet::new()
                    }
                    Expr::Atom(Opcode::ChanNew) => {
                        for arg in items.iter().skip(1) {
                            self.eval_expr(arg, state, line);
                        }
                        self.alloc_handle(state, HandleFamily::Channel, line)
                    }
                    Expr::Atom(Opcode::ChanSend) => {
                        if let Some(h) = items.get(1) {
                            self.check_use(state, h, HandleFamily::Channel, "ChanSend", line);
                        }
                        for arg in items.iter().skip(2) {
                            self.eval_expr(arg, state, line);
                        }
                        BTreeSet::new()
                    }
                    Expr::Atom(Opcode::ChanRecv) => {
                        if let Some(h) = items.get(1) {
                            self.check_use(state, h, HandleFamily::Channel, "ChanRecv", line);
                        }
                        BTreeSet::new()
                    }
                    Expr::Atom(Opcode::ChanClose) => {
                        // ChanClose closes the channel for sends; only ChanDrop frees ownership.
                        if let Some(h) = items.get(1) {
                            self.check_use(state, h, HandleFamily::Channel, "ChanClose", line);
                        }
                        BTreeSet::new()
                    }
                    Expr::Atom(Opcode::ChanDrop) => {
                        if let Some(arg) = items.get(1) {
                            self.release_handle(state, arg, HandleFamily::Channel, line);
                        }
                        BTreeSet::new()
                    }
                    Expr::Atom(Opcode::FFIOpen) => {
                        for arg in items.iter().skip(1) {
                            self.eval_expr(arg, state, line);
                        }
                        self.alloc_handle(state, HandleFamily::Ffi, line)
                    }
                    Expr::Atom(Opcode::FFISym) => {
                        if let Some(lib) = items.get(1) {
                            self.check_use(state, lib, HandleFamily::Ffi, "FFISym", line);
                        }
                        BTreeSet::new()
                    }
                    Expr::Atom(Opcode::FFICall0)
                    | Expr::Atom(Opcode::FFICall1)
                    | Expr::Atom(Opcode::FFICall2) => {
                        let op_name = match head {
                            Expr::Atom(Opcode::FFICall0) => "FFICall0",
                            Expr::Atom(Opcode::FFICall1) => "FFICall1",
                            _ => "FFICall2",
                        };
                        if let Some(sym) = items.get(1) {
                            self.check_ffi_sym_call(state, sym, op_name, line);
                        }
                        for arg in items.iter().skip(2) {
                            self.eval_expr(arg, state, line);
                        }
                        BTreeSet::new()
                    }
                    Expr::Atom(Opcode::FFIClose) => {
                        if let Some(arg) = items.get(1) {
                            self.release_handle(state, arg, HandleFamily::Ffi, line);
                        }
                        BTreeSet::new()
                    }
                    Expr::Atom(Opcode::Set) => {
                        if let (Some(Expr::Ident(var)), Some(rhs)) = (items.get(1), items.get(2)) {
                            // Track symbol -> parent FFI library borrow (distinct from library ownership).
                            if let Expr::List(rhs_items) = rhs {
                                if let (Some(Expr::Atom(Opcode::FFISym)), Some(lib_expr)) =
                                    (rhs_items.first(), rhs_items.get(1))
                                {
                                    self.check_use(
                                        state,
                                        lib_expr,
                                        HandleFamily::Ffi,
                                        "FFISym",
                                        line,
                                    );
                                    if let Expr::Ident(lib_name) = lib_expr {
                                        if let Some(lib_ids) = state.bindings.get(lib_name).cloned()
                                        {
                                            state.sym_parent_libs.insert(var.clone(), lib_ids);
                                        }
                                    }
                                    state.bindings.remove(var);
                                    return BTreeSet::new();
                                }
                            }
                            state.sym_parent_libs.remove(var);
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
                                if let Some((fam, ResourceState::Live)) =
                                    state.resources.get(&id).copied()
                                {
                                    state.resources.insert(id, (fam, ResourceState::Returned));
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
                        let mut other_state = state.clone();
                        if let Some(t) = items.get(2) {
                            self.eval_expr(t, state, line);
                        }
                        if let Some(e) = items.get(3) {
                            self.eval_expr(e, &mut other_state, line);
                        }
                        state.join_in_place(other_state);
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
                        let callee_name = match items.get(1) {
                            Some(Expr::Ident(n)) => Some(n.as_str()),
                            _ => None,
                        };
                        let summary = callee_name.and_then(|n| self.summaries.get(n));
                        for (arg_idx, arg) in items.iter().skip(2).enumerate() {
                            if let Some(fam) =
                                summary.and_then(|s| s.released_params.get(&arg_idx).copied())
                            {
                                self.release_handle(state, arg, fam, line);
                            } else {
                                let ids = self.eval_expr(arg, state, line);
                                for id in ids {
                                    if let Some((
                                        fam,
                                        ResourceState::Live | ResourceState::MaybeReleased,
                                    )) = state.resources.get(&id).copied()
                                    {
                                        state.resources.insert(id, (fam, ResourceState::Escaped));
                                    }
                                }
                            }
                        }
                        if let Some(ret_fam) = summary.and_then(|s| s.returns_family) {
                            return self.alloc_handle(state, ret_fam, line);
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
        for (&id, &(fam, st)) in &state.resources {
            if st == ResourceState::Live {
                let line = self.acq_lines.get(&id).copied().flatten();
                self.push_finding(
                    "E_OWN_LEAK",
                    "warning",
                    fam,
                    "possible",
                    id,
                    line,
                    format!(
                        "{} handle acquired here may never be released on all paths",
                        fam.as_str()
                    ),
                    match fam {
                        HandleFamily::StrBuf => "Call (SBFree handle) before leaving scope or return the handle to transfer ownership.",
                        HandleFamily::Mutex => "Call (MutexDrop handle) before leaving scope or return the handle to transfer ownership.",
                        HandleFamily::Channel => "Call (ChanDrop handle) before leaving scope or return the handle to transfer ownership.",
                        HandleFamily::Ffi => "Call (FFIClose handle) after symbol calls complete or return the handle to transfer ownership.",
                    },
                );
            }
        }
    }
}

/// Run the opt-in M1–M4 ownership analysis (`StrBuf`, `Mutex`, `Channel`, `FFI`)
/// across top-level code and each function.
pub fn analyze_strbuf_ownership(program: &Program, spans: Option<&[SpanNode]>) -> OwnershipReport {
    let summaries = build_fn_summaries(program);
    let mut all_findings = Vec::new();
    let mut coverage_incomplete = false;

    // 1. Top-level pass
    let mut top = Analyzer::new("top_level".to_string(), &summaries);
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
        let mut fa = Analyzer::new(fname.clone(), &summaries);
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

// --- M6: Incremental function-level ownership cache ---

const CHECKPOINT_STRIDE: usize = 32;
const MAX_CHECKPOINTS: usize = 128;
const MAX_CHECKPOINT_BUDGET_BYTES: usize = 3 * 1024 * 1024;

fn adaptive_stride(total_stmts: usize) -> usize {
    total_stmts.div_ceil(MAX_CHECKPOINTS).max(CHECKPOINT_STRIDE)
}

fn estimate_checkpoint_bytes(cp: &TopStmtCheckpoint) -> usize {
    let bindings = cp.state_after.bindings.len().saturating_mul(128);
    let sym_libs = cp.state_after.sym_parent_libs.len().saturating_mul(128);
    let resources = cp.state_after.resources.len().saturating_mul(64);
    let acq_lines = cp.acq_lines.len().saturating_mul(48);
    let findings = cp.findings.len().saturating_mul(256);
    let emitted = cp.emitted.len().saturating_mul(128);
    std::mem::size_of::<TopStmtCheckpoint>()
        + bindings
        + sym_libs
        + resources
        + acq_lines
        + findings
        + emitted
}

/// Compact 24-byte per-statement metadata entry (`line_plus_one == 0` means `None`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StmtMeta {
    stmt_hash: u64,
    deps_summary_hash: u64,
    line_plus_one: u32,
}

impl StmtMeta {
    fn new(stmt_hash: u64, deps_summary_hash: u64, line: Option<usize>) -> Self {
        let line_plus_one = line
            .and_then(|l| u32::try_from(l.saturating_add(1)).ok())
            .unwrap_or(0);
        Self {
            stmt_hash,
            deps_summary_hash,
            line_plus_one,
        }
    }

    fn matches(self, stmt_hash: u64, deps_summary_hash: u64, line: Option<usize>) -> bool {
        let expected_line = line
            .and_then(|l| u32::try_from(l.saturating_add(1)).ok())
            .unwrap_or(0);
        self.stmt_hash == stmt_hash
            && self.deps_summary_hash == deps_summary_hash
            && self.line_plus_one == expected_line
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CacheStats {
    pub fn_hits: usize,
    pub fn_misses: usize,
    pub top_level_hit: bool,
    pub top_prefix_reused: usize,
    pub top_stmts_recomputed: usize,
    pub retained_checkpoints: usize,
    pub checkpoint_stride: usize,
    pub checkpoint_bytes: usize,
}

#[derive(Debug, Clone)]
struct CachedFnEntry {
    ast_hash: u64,
    deps_summary_hash: u64,
    fn_line: Option<usize>,
    findings: Vec<OwnershipFinding>,
    coverage_incomplete: bool,
}

#[derive(Debug, Clone)]
struct TopStmtCheckpoint {
    /// 1-based prefix length covered by this snapshot.
    after_stmt_idx: usize,
    state_after: AbstractState,
    next_id: usize,
    acq_lines: BTreeMap<usize, Option<usize>>,
    findings: Vec<OwnershipFinding>,
    emitted: BTreeSet<(String, String, String, Option<usize>)>,
    coverage_incomplete: bool,
}

/// Incremental per-function and bounded-stride top-level prefix cache (M6–M8).
///
/// Stores compact per-statement hashes (`O(N)`) and full state checkpoints only
/// every `CHECKPOINT_STRIDE` statements (capped at `MAX_CHECKPOINTS`) to prevent
/// quadratic memory growth on large files while guaranteeing exact equivalence
/// with full analysis.
#[derive(Debug, Default)]
pub struct OwnershipCache {
    summary_hashes: BTreeMap<String, u64>,
    fn_entries: BTreeMap<String, CachedFnEntry>,
    top_stmt_meta: Vec<StmtMeta>,
    top_checkpoints: Vec<TopStmtCheckpoint>,
    pub last_stats: CacheStats,
}

fn fnv1a_byte(h: &mut u64, b: u8) {
    *h ^= u64::from(b);
    *h = h.wrapping_mul(0x100000001b3);
}

fn fnv1a_str(h: &mut u64, s: &str) {
    for b in s.bytes() {
        fnv1a_byte(h, b);
    }
    fnv1a_byte(h, 0xff);
}

fn fnv1a_u64(h: &mut u64, v: u64) {
    for b in v.to_le_bytes() {
        fnv1a_byte(h, b);
    }
}

struct FnvHasher(u64);

impl std::hash::Hasher for FnvHasher {
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            fnv1a_byte(&mut self.0, *b);
        }
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

fn hash_summary(s: &FnSummary) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    fnv1a_u64(&mut h, s.released_params.len() as u64);
    for (idx, fam) in &s.released_params {
        fnv1a_u64(&mut h, *idx as u64);
        fnv1a_str(&mut h, fam.as_str());
    }
    match s.returns_family {
        Some(fam) => {
            fnv1a_byte(&mut h, 1);
            fnv1a_str(&mut h, fam.as_str());
        }
        None => fnv1a_byte(&mut h, 0),
    }
    h
}

fn hash_opcode(op: &Opcode, h: &mut u64) {
    use std::hash::Hash;
    fnv1a_byte(h, 1);
    let mut hasher = FnvHasher(*h);
    std::mem::discriminant(op).hash(&mut hasher);
    *h = hasher.0;
    match op {
        Opcode::Syscall(n) => fnv1a_u64(h, u64::from(*n)),
        Opcode::ConstI32(n) => fnv1a_u64(h, *n as u32 as u64),
        Opcode::ConstF64(f) => fnv1a_u64(h, f.to_bits()),
        Opcode::ConstStr(s) => fnv1a_str(h, s),
        _ => {}
    }
}

fn hash_expr_and_deps(
    expr: &Expr,
    h: &mut u64,
    dh: &mut u64,
    summary_hashes: &BTreeMap<String, u64>,
) {
    match expr {
        Expr::Atom(op) => hash_opcode(op, h),
        Expr::Ident(s) => {
            fnv1a_byte(h, 2);
            fnv1a_str(h, s);
        }
        Expr::List(items) => {
            if let (Some(Expr::Atom(Opcode::Call)), Some(Expr::Ident(callee))) =
                (items.first(), items.get(1))
            {
                fnv1a_str(dh, callee);
                fnv1a_u64(dh, summary_hashes.get(callee).copied().unwrap_or(0));
            }
            fnv1a_byte(h, 3);
            fnv1a_u64(h, items.len() as u64);
            for item in items {
                hash_expr_and_deps(item, h, dh, summary_hashes);
            }
        }
    }
}

impl OwnershipCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Remove all cached entries (e.g. on workspace reset).
    pub fn clear(&mut self) {
        self.summary_hashes.clear();
        self.fn_entries.clear();
        self.top_stmt_meta.clear();
        self.top_checkpoints.clear();
        self.last_stats = CacheStats::default();
    }

    pub fn retained_checkpoints(&self) -> usize {
        self.top_checkpoints.len()
    }

    pub fn retained_meta_len(&self) -> usize {
        self.top_stmt_meta.len()
    }

    pub fn meta_entry_bytes() -> usize {
        std::mem::size_of::<StmtMeta>()
    }

    pub fn estimated_checkpoint_bytes(&self) -> usize {
        self.top_checkpoints
            .iter()
            .map(estimate_checkpoint_bytes)
            .sum()
    }

    pub fn max_checkpoint_budget_bytes() -> usize {
        MAX_CHECKPOINT_BUDGET_BYTES
    }
}

/// Incremental M6 ownership analysis reusing unchanged function and top-level entries.
/// Re-evaluates any function whose own AST, line, or callee summary changed.
pub fn analyze_ownership_incremental(
    program: &Program,
    spans: Option<&[SpanNode]>,
    cache: &mut OwnershipCache,
) -> OwnershipReport {
    let summaries = build_fn_summaries(program);
    let mut new_summary_hashes = BTreeMap::new();
    for (name, sum) in &summaries {
        new_summary_hashes.insert(name.clone(), hash_summary(sum));
    }

    let mut all_findings = Vec::new();
    let mut coverage_incomplete = false;
    let mut stats = CacheStats::default();

    // 1. Top-level incremental prefix checkpointing (M7, zero-alloc single-pass hash)
    let mut top_stmts: Vec<(usize, &Expr, Option<usize>, u64, u64)> = Vec::new();
    for (idx, expr) in program.exprs.iter().enumerate() {
        if matches!(expr, Expr::List(items) if matches!(items.first(), Some(Expr::Atom(Opcode::Fn))))
        {
            continue;
        }
        let line = spans.and_then(|s| s.get(idx)).map(|n| n.span().line);
        let mut sh: u64 = 0xcbf29ce484222325;
        let mut dh: u64 = 0xcbf29ce484222325;
        fnv1a_u64(&mut sh, line.unwrap_or(0) as u64);
        hash_expr_and_deps(expr, &mut sh, &mut dh, &new_summary_hashes);
        top_stmts.push((idx, expr, line, sh, dh));
    }

    let mut prefix_len = 0;
    for (stmt_i, &(_, _, line, sh, dh)) in top_stmts.iter().enumerate() {
        let Some(&old) = cache.top_stmt_meta.get(stmt_i) else {
            break;
        };
        if old.matches(sh, dh, line) {
            prefix_len += 1;
        } else {
            break;
        }
    }

    let stride = adaptive_stride(top_stmts.len());
    stats.checkpoint_stride = stride;

    // Resume from the nearest sparse checkpoint <= prefix_len.
    let mut resume_idx = 0;
    let mut top = Analyzer::new("top_level".to_string(), &summaries);
    let mut top_state = AbstractState::new();
    cache
        .top_checkpoints
        .retain(|cp| cp.after_stmt_idx <= prefix_len);
    if let Some(cp) = cache.top_checkpoints.last() {
        resume_idx = cp.after_stmt_idx;
        top_state = cp.state_after.clone();
        top.next_id = cp.next_id;
        top.acq_lines = cp.acq_lines.clone();
        top.findings = cp.findings.clone();
        top.emitted = cp.emitted.clone();
        top.coverage_incomplete = cp.coverage_incomplete;
    }

    stats.top_prefix_reused = resume_idx;
    stats.top_stmts_recomputed = top_stmts.len() - resume_idx;
    stats.top_level_hit =
        prefix_len == top_stmts.len() && top_stmts.len() == cache.top_stmt_meta.len();

    for (offset, &(_, expr, line, _, _)) in top_stmts[resume_idx..].iter().enumerate() {
        let stmt_num = resume_idx + offset + 1;
        top.eval_expr(expr, &mut top_state, line);
        let should_save = stmt_num % stride == 0
            && cache
                .top_checkpoints
                .last()
                .is_none_or(|last| stmt_num.saturating_sub(last.after_stmt_idx) >= stride)
            && cache.top_checkpoints.len() < MAX_CHECKPOINTS;
        if should_save {
            cache.top_checkpoints.push(TopStmtCheckpoint {
                after_stmt_idx: stmt_num,
                state_after: top_state.clone(),
                next_id: top.next_id,
                acq_lines: top.acq_lines.clone(),
                findings: top.findings.clone(),
                emitted: top.emitted.clone(),
                coverage_incomplete: top.coverage_incomplete,
            });
            // M10 byte-budget enforcement: thin older checkpoints while preserving
            // full state (including released handles) inside every retained snapshot.
            while cache.top_checkpoints.len() > 1
                && cache.estimated_checkpoint_bytes() > MAX_CHECKPOINT_BUDGET_BYTES
            {
                let mut kept = Vec::with_capacity(cache.top_checkpoints.len().div_ceil(2));
                let last_idx = cache.top_checkpoints.len() - 1;
                for (i, cp) in cache.top_checkpoints.drain(..).enumerate() {
                    if i % 2 == 1 || i == last_idx {
                        kept.push(cp);
                    }
                }
                cache.top_checkpoints = kept;
            }
            if cache.top_checkpoints.len() == 1
                && cache.estimated_checkpoint_bytes() > MAX_CHECKPOINT_BUDGET_BYTES
            {
                cache.top_checkpoints.clear();
            }
        }
    }
    cache.top_stmt_meta = top_stmts
        .iter()
        .map(|&(_, _, line, sh, dh)| StmtMeta::new(sh, dh, line))
        .collect();
    stats.retained_checkpoints = cache.top_checkpoints.len();
    stats.checkpoint_bytes = cache.estimated_checkpoint_bytes();
    top.finalize_leaks(&top_state);
    coverage_incomplete |= top.coverage_incomplete;
    all_findings.extend(top.findings);

    // 2. Per-function incremental check (prune deleted functions)
    let mut live_fn_names = BTreeSet::new();
    for (idx, expr) in program.exprs.iter().enumerate() {
        let Expr::List(items) = expr else {
            continue;
        };
        let (Some(Expr::Atom(Opcode::Fn)), Some(Expr::Ident(fname))) =
            (items.first(), items.get(1))
        else {
            continue;
        };
        live_fn_names.insert(fname.clone());
        let fn_line = spans.and_then(|s| s.get(idx)).map(|n| n.span().line);
        let mut fn_hash: u64 = 0xcbf29ce484222325;
        let mut deps_hash: u64 = 0xcbf29ce484222325;
        hash_expr_and_deps(expr, &mut fn_hash, &mut deps_hash, &new_summary_hashes);

        let hit = cache.fn_entries.get(fname).filter(|e| {
            e.ast_hash == fn_hash && e.deps_summary_hash == deps_hash && e.fn_line == fn_line
        });
        if let Some(entry) = hit {
            stats.fn_hits += 1;
            coverage_incomplete |= entry.coverage_incomplete;
            all_findings.extend(entry.findings.iter().cloned());
        } else {
            stats.fn_misses += 1;
            let mut fa = Analyzer::new(fname.clone(), &summaries);
            let mut fstate = AbstractState::new();
            for body_expr in items.iter().skip(3) {
                fa.eval_expr(body_expr, &mut fstate, fn_line);
            }
            fa.finalize_leaks(&fstate);
            coverage_incomplete |= fa.coverage_incomplete;
            all_findings.extend(fa.findings.iter().cloned());
            cache.fn_entries.insert(
                fname.clone(),
                CachedFnEntry {
                    ast_hash: fn_hash,
                    deps_summary_hash: deps_hash,
                    fn_line,
                    findings: fa.findings,
                    coverage_incomplete: fa.coverage_incomplete,
                },
            );
        }
    }

    cache
        .fn_entries
        .retain(|name, _| live_fn_names.contains(name));
    cache.summary_hashes = new_summary_hashes;
    cache.last_stats = stats;

    OwnershipReport {
        findings: all_findings,
        coverage_incomplete,
    }
}
