use super::analysis::stmts_are_fast_path_safe;
use super::c_syntax::escape_c_string;
use super::{CodegenError, Compiler, LoweringCtx, ValType};
use llir_syntax::ast::{Expr, Opcode};
use std::collections::{HashMap, HashSet};

struct RouteEntry<'a> {
    idx: usize,
    method: String,
    pattern: String,
    has_params: bool,
    body: &'a [Expr],
}

struct RouteTrieEmitCtx<'out, 'route> {
    out: &'out mut String,
    routes: &'out [RouteEntry<'route>],
}

struct RouteTrieNode {
    min_idx: usize,
    wildcard_routes: Vec<usize>,
    terminal_routes: Vec<usize>,
    exact_children: std::collections::BTreeMap<String, RouteTrieNode>,
    param_child: Option<Box<RouteTrieNode>>,
}

impl Default for RouteTrieNode {
    fn default() -> Self {
        Self {
            min_idx: usize::MAX,
            wildcard_routes: Vec::new(),
            terminal_routes: Vec::new(),
            exact_children: std::collections::BTreeMap::new(),
            param_child: None,
        }
    }
}

impl RouteTrieNode {
    fn new() -> Self {
        Self::default()
    }

    fn insert(&mut self, segs: &[&str], route_idx: usize) {
        if route_idx < self.min_idx {
            self.min_idx = route_idx;
        }
        if segs.is_empty() {
            self.terminal_routes.push(route_idx);
            return;
        }
        let seg = segs[0];
        if seg.starts_with('*') {
            self.wildcard_routes.push(route_idx);
            return;
        }
        if seg.len() >= 3 && seg.starts_with('{') && seg.ends_with('}') {
            let pc = self
                .param_child
                .get_or_insert_with(|| Box::new(RouteTrieNode::new()));
            pc.insert(&segs[1..], route_idx);
        } else {
            let ec = self.exact_children.entry(seg.to_string()).or_default();
            ec.insert(&segs[1..], route_idx);
        }
    }
}

impl Compiler {
    pub(super) fn lower_route_body_block(
        header: &str,
        body: &[Expr],
        ctx: &mut LoweringCtx,
        indent: usize,
        depth: usize,
        param_sync: Option<(&str, &str)>,
    ) -> Result<String, CodegenError> {
        let pad = " ".repeat(indent);
        if let Some(fn_bodies) = ctx.fast_path_fn_bodies {
            if !stmts_are_fast_path_safe(body, fn_bodies) {
                return Ok(format!(
                    "{}{} {{ llir_tls_set_req(NULL, -1); return 0; }}\n",
                    pad, header
                ));
            }
        }
        let outer_keys: HashSet<String> = ctx.scope.keys().cloned().collect();
        let mut route_scope = ctx.scope.clone();
        let mut route_locals: HashMap<String, ValType> = HashMap::new();
        for _ in 0..2 {
            for item in body {
                Self::collect_locals(
                    item,
                    ctx.fn_sigs,
                    ctx.structs,
                    &mut route_scope,
                    &mut route_locals,
                    depth + 1,
                )?;
            }
        }
        let mut s = format!("{}{} {{\n", pad, header);
        if let Some((m_esc, p_esc)) = param_sync {
            s.push_str(&format!(
                "{}    (void)llir_route_match(llir_curr_req, {}, {});\n",
                pad, m_esc, p_esc
            ));
        }
        s.push_str(&format!("{}    llir_handled = 1;\n", pad));
        let mut sorted_rl: Vec<String> = route_locals.keys().cloned().collect();
        sorted_rl.sort();
        for vname in &sorted_rl {
            if !outer_keys.contains(vname) {
                s.push_str(&Self::emit_local_decl(
                    vname,
                    route_locals[vname],
                    indent + 4,
                ));
            }
        }
        let mut rctx = LoweringCtx {
            fn_sigs: ctx.fn_sigs,
            structs: ctx.structs,
            enums: ctx.enums,
            promoted_globals: ctx.promoted_globals,
            promoted_struct_globals: ctx.promoted_struct_globals,
            scope: &mut route_scope,
            thread_idx: ctx.thread_idx,
            ui_cb_idx: ctx.ui_cb_idx,
            serve_idx: ctx.serve_idx,
            loop_idx: ctx.loop_idx,
            loop_depth: 0,
            loop_arena_active: false,
            enclosing_body: None,
            standalone: ctx.standalone,
            allow_scratch_reset: ctx.allow_scratch_reset,
            in_main: ctx.in_main,
            has_curr_req: ctx.has_curr_req,
            workers_started: ctx.workers_started,
            serve_done_label: ctx.serve_done_label.clone(),
            in_route: true,
            fn_ret_type: ctx.fn_ret_type,
            fast_path_fn_bodies: ctx.fast_path_fn_bodies,
            serve_fast_ids: ctx.serve_fast_ids,
        };
        for item in body {
            s.push_str(&Self::lower_stmt(item, &mut rctx, indent + 4, depth + 1)?);
        }
        if header.starts_with("case ") {
            s.push_str(&format!("{}    break;\n", pad));
        }
        s.push_str(&format!("{}}}\n", pad));
        Ok(s)
    }

    fn emit_route_method_checks(
        out: &mut String,
        route_indices: &[usize],
        routes: &[RouteEntry],
        pad: &str,
    ) -> Result<(), CodegenError> {
        for &idx in route_indices {
            let m = &routes[idx].method;
            if m == "*" {
                out.push_str(&format!(
                    "{}if (_best > {}) {{ _best = {}; }}\n",
                    pad, idx, idx
                ));
            } else {
                let m_esc = escape_c_string(m)?;
                out.push_str(&format!(
                    "{}if (_best > {} && llir_rt_streq(_rm, {})) {{ _best = {}; }}\n",
                    pad, idx, m_esc, idx
                ));
            }
        }
        Ok(())
    }

    fn emit_route_trie_node(
        emit: &mut RouteTrieEmitCtx<'_, '_>,
        node: &RouteTrieNode,
        rp_var: &str,
        can_terminate: bool,
        can_wildcard: bool,
        depth: usize,
        indent: usize,
    ) -> Result<(), CodegenError> {
        let pad = " ".repeat(indent);
        if can_wildcard && !node.wildcard_routes.is_empty() {
            Self::emit_route_method_checks(emit.out, &node.wildcard_routes, emit.routes, &pad)?;
        }
        if can_terminate && !node.terminal_routes.is_empty() {
            if depth == 0 {
                emit.out
                    .push_str(&format!("{}if (*{} == '\\0') {{\n", pad, rp_var));
                Self::emit_route_method_checks(
                    emit.out,
                    &node.terminal_routes,
                    emit.routes,
                    &format!("{}    ", pad),
                )?;
                emit.out.push_str(&format!("{}}}\n", pad));
            } else {
                Self::emit_route_method_checks(emit.out, &node.terminal_routes, emit.routes, &pad)?;
            }
        }
        if node.exact_children.is_empty() && node.param_child.is_none() {
            return Ok(());
        }
        let guard_start = if depth == 0 {
            format!(
                "{}if (*{} != '\\0' && _best > {}) {{\n",
                pad, rp_var, node.min_idx
            )
        } else {
            format!("{}if (_best > {}) {{\n", pad, node.min_idx)
        };
        emit.out.push_str(&guard_start);
        let ipad = format!("{}    ", pad);
        let sl_var = format!("_sl_{}", depth);
        let slen_var = format!("_slen_{}", depth);
        let next_rp_var = format!("_nrp_{}", depth);
        emit.out
            .push_str(&format!("{}size_t {} = 0;\n", ipad, slen_var));
        emit.out.push_str(&format!(
            "{}const char* {} = llir_rt_seg_scan({}, &{});\n",
            ipad, sl_var, rp_var, slen_var
        ));
        emit.out.push_str(&format!(
            "{}const char* {} = {} ? ({} + 1) : \"\";\n{} (void){};\n",
            ipad, next_rp_var, sl_var, sl_var, ipad, next_rp_var
        ));

        if !node.exact_children.is_empty() {
            let mut by_len: std::collections::BTreeMap<usize, Vec<(&str, &RouteTrieNode)>> =
                std::collections::BTreeMap::new();
            for (seg, child) in &node.exact_children {
                by_len
                    .entry(seg.len())
                    .or_default()
                    .push((seg.as_str(), child));
            }
            emit.out
                .push_str(&format!("{}switch ({}) {{\n", ipad, slen_var));
            for (slen, entries) in by_len {
                emit.out
                    .push_str(&format!("{}    case {}: {{\n", ipad, slen));
                for (i, (seg, child)) in entries.iter().enumerate() {
                    let kw = if i == 0 { "if" } else { "else if" };
                    let cond = if slen == 0 {
                        format!("_best > {}", child.min_idx)
                    } else {
                        let seg_esc = escape_c_string(seg)?;
                        format!(
                            "_best > {} && llir_rt_memeq({}, {}, {})",
                            child.min_idx, rp_var, seg_esc, slen
                        )
                    };
                    emit.out
                        .push_str(&format!("{}        {} ({}) {{\n", ipad, kw, cond));
                    if !child.terminal_routes.is_empty() {
                        emit.out
                            .push_str(&format!("{}            if (!{}) {{\n", ipad, sl_var));
                        Self::emit_route_method_checks(
                            emit.out,
                            &child.terminal_routes,
                            emit.routes,
                            &format!("{}                ", ipad),
                        )?;
                        emit.out.push_str(&format!("{}            }}\n", ipad));
                    }
                    if !child.wildcard_routes.is_empty()
                        || !child.exact_children.is_empty()
                        || child.param_child.is_some()
                    {
                        emit.out
                            .push_str(&format!("{}            if ({}) {{\n", ipad, sl_var));
                        Self::emit_route_trie_node(
                            emit,
                            child,
                            &next_rp_var,
                            false,
                            true,
                            depth + 1,
                            indent + 16,
                        )?;
                        emit.out.push_str(&format!("{}            }}\n", ipad));
                    }
                    emit.out.push_str(&format!("{}        }}\n", ipad));
                }
                emit.out.push_str(&format!("{}        break;\n", ipad));
                emit.out.push_str(&format!("{}    }}\n", ipad));
            }
            emit.out.push_str(&format!("{}    default: break;\n", ipad));
            emit.out.push_str(&format!("{}}}\n", ipad));
        }

        if let Some(ref pchild) = node.param_child {
            emit.out.push_str(&format!(
                "{}if ({} > 0 && _best > {}) {{\n",
                ipad, slen_var, pchild.min_idx
            ));
            if !pchild.terminal_routes.is_empty() {
                emit.out
                    .push_str(&format!("{}    if (!{}) {{\n", ipad, sl_var));
                Self::emit_route_method_checks(
                    emit.out,
                    &pchild.terminal_routes,
                    emit.routes,
                    &format!("{}        ", ipad),
                )?;
                emit.out.push_str(&format!("{}    }}\n", ipad));
            }
            if !pchild.wildcard_routes.is_empty()
                || !pchild.exact_children.is_empty()
                || pchild.param_child.is_some()
            {
                emit.out
                    .push_str(&format!("{}    if ({}) {{\n", ipad, sl_var));
                Self::emit_route_trie_node(
                    emit,
                    pchild,
                    &next_rp_var,
                    false,
                    true,
                    depth + 1,
                    indent + 12,
                )?;
                emit.out.push_str(&format!("{}    }}\n", ipad));
            }
            emit.out.push_str(&format!("{}}}\n", ipad));
        }

        emit.out.push_str(&format!("{}}}\n", pad));
        Ok(())
    }

    pub(super) fn lower_serve_body_with_route_trie(
        items: &[Expr],
        ctx: &mut LoweringCtx,
        indent: usize,
        out: &mut String,
    ) -> Result<(), CodegenError> {
        let pad = " ".repeat(indent);
        let mut i = 0;
        while i < items.len() {
            let mut run: Vec<RouteEntry> = Vec::new();
            let mut j = i;
            while j < items.len() {
                if let Expr::List(list) = &items[j] {
                    if list.len() >= 4 && list[0] == Expr::Atom(Opcode::Route) {
                        if let (Expr::Atom(Opcode::ConstStr(m)), Expr::Atom(Opcode::ConstStr(p))) =
                            (&list[1], &list[2])
                        {
                            let stripped = p.strip_prefix('/').unwrap_or(p.as_str());
                            let has_params = stripped.split('/').any(|seg| {
                                seg.len() >= 3 && seg.starts_with('{') && seg.ends_with('}')
                            });
                            run.push(RouteEntry {
                                idx: run.len(),
                                method: m.clone(),
                                pattern: p.clone(),
                                has_params,
                                body: &list[3..],
                            });
                            j += 1;
                            continue;
                        }
                    }
                }
                break;
            }
            if run.len() >= 2 {
                let mut trie = RouteTrieNode::new();
                for r in &run {
                    let p = r.pattern.strip_prefix('/').unwrap_or(r.pattern.as_str());
                    if p.is_empty() {
                        trie.insert(&[], r.idx);
                    } else {
                        let segs: Vec<&str> = p.split('/').collect();
                        trie.insert(&segs, r.idx);
                    }
                }
                out.push_str(&format!("{}if (!llir_handled) {{\n", pad));
                out.push_str(&format!("{}    int _best = {};\n", pad, run.len()));
                out.push_str(&format!(
                    "{}    const char* _rp = (llir_curr_req && llir_curr_req->path) ? llir_curr_req->path : \"\";\n",
                    pad
                ));
                out.push_str(&format!("{}    if (*_rp == '/') _rp++;\n", pad));
                out.push_str(&format!(
                    "{}    const char* _rm = (llir_curr_req && llir_curr_req->method) ? llir_curr_req->method : \"\";\n",
                    pad
                ));
                out.push_str(&format!("{}    (void)_rm; (void)_rp;\n", pad));
                let mut emit = RouteTrieEmitCtx { out, routes: &run };
                Self::emit_route_trie_node(&mut emit, &trie, "_rp", true, true, 0, indent + 4)?;
                out.push_str(&format!("{}    switch (_best) {{\n", pad));
                for r in &run {
                    let sync = if r.has_params {
                        Some((escape_c_string(&r.method)?, escape_c_string(&r.pattern)?))
                    } else {
                        None
                    };
                    let sync_ref = sync.as_ref().map(|(m, p)| (m.as_str(), p.as_str()));
                    out.push_str(&Self::lower_route_body_block(
                        &format!("case {}:", r.idx),
                        r.body,
                        ctx,
                        indent + 8,
                        0,
                        sync_ref,
                    )?);
                }
                out.push_str(&format!("{}        default: break;\n", pad));
                out.push_str(&format!("{}    }}\n", pad));
                out.push_str(&format!("{}}}\n", pad));
                i = j;
            } else {
                out.push_str(&Self::lower_stmt(&items[i], ctx, indent, 0)?);
                i += 1;
            }
        }
        Ok(())
    }
}
