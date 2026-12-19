use super::{LoweringCtx, ValType};
use llir_syntax::ast::{Expr, Opcode};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FastPathKind {
    None,
    AllInline,
    Selective,
}

fn fast_path_op_allowed(op: &Opcode) -> bool {
    matches!(
        op,
        Opcode::ReqMethod
            | Opcode::ReqPath
            | Opcode::ReqBody
            | Opcode::RespHeader
            | Opcode::Resp
            | Opcode::Route
            | Opcode::Param
            | Opcode::ReqQuery
            | Opcode::ReqHeader
            | Opcode::ReqId
            | Opcode::HttpHeader
            | Opcode::HttpRespHeader
            | Opcode::ArgCount
            | Opcode::ArgGet
            | Opcode::JGet
            | Opcode::JPath
            | Opcode::JDec
            | Opcode::JEnc
            | Opcode::Cat
            | Opcode::Len
            | Opcode::EqS
            | Opcode::EqSCT
            | Opcode::Has
            | Opcode::Str
            | Opcode::IntCast
            | Opcode::FltCast
            | Opcode::Round
            | Opcode::SubStr
            | Opcode::Idx
            | Opcode::Split
            | Opcode::Words
            | Opcode::Join
            | Opcode::Starts
            | Opcode::ByteAt
            | Opcode::Chr
            | Opcode::SBNew
            | Opcode::SBPush
            | Opcode::SBStr
            | Opcode::SBLen
            | Opcode::SBFree
            | Opcode::Ends
            | Opcode::Trim
            | Opcode::Lower
            | Opcode::Upper
            | Opcode::Rep
            | Opcode::UrlEnc
            | Opcode::UrlDec
            | Opcode::VecNew
            | Opcode::VecLit
            | Opcode::Push
            | Opcode::VGet
            | Opcode::VSet
            | Opcode::VLen
            | Opcode::MapNew
            | Opcode::MapLit
            | Opcode::MSet
            | Opcode::MGet
            | Opcode::MDel
            | Opcode::MHas
            | Opcode::MKeys
            | Opcode::B64Enc
            | Opcode::B64Dec
            | Opcode::SHA256
            | Opcode::HMAC
            | Opcode::RxMatch
            | Opcode::RxFind
            | Opcode::RxRep
            | Opcode::CSVDec
            | Opcode::CSVEnc
            | Opcode::If
            | Opcode::Do
            | Opcode::Ret
            | Opcode::Ok
            | Opcode::Fail
            | Opcode::Result
            | Opcode::IsOk
            | Opcode::ResultValue
            | Opcode::ResultError
            | Opcode::Try
            | Opcode::UnwrapOr
            | Opcode::Shared
            | Opcode::Share
            | Opcode::Weak
            | Opcode::Upgrade
            | Opcode::SharedGet
            | Opcode::Drop
            | Opcode::MutexNew
            | Opcode::MutexLock
            | Opcode::MutexUnlock
            | Opcode::MutexDrop
            | Opcode::ChanNew
            | Opcode::ChanSend
            | Opcode::ChanRecv
            | Opcode::ChanClose
            | Opcode::ChanDrop
            | Opcode::WaitTasks
            | Opcode::FFIOpen
            | Opcode::FFISym
            | Opcode::FFICall0
            | Opcode::FFICall1
            | Opcode::FFICall2
            | Opcode::FFIClose
            | Opcode::New
            | Opcode::Field
            | Opcode::FieldSet
            | Opcode::Call
            | Opcode::Arr
            | Opcode::Put
            | Opcode::Get
            | Opcode::Env
            | Opcode::Epoch
            | Opcode::TParse
            | Opcode::TFmt
            | Opcode::UUID
            | Opcode::Err
            | Opcode::ErrClr
            | Opcode::Set
            | Opcode::Add
            | Opcode::Sub
            | Opcode::Mul
            | Opcode::Div
            | Opcode::Mod
            | Opcode::Eq
            | Opcode::Neq
            | Opcode::Lt
            | Opcode::Gt
            | Opcode::Lte
            | Opcode::Gte
            | Opcode::And
            | Opcode::Or
            | Opcode::Not
            | Opcode::ConstI32(_)
            | Opcode::ConstF64(_)
            | Opcode::ConstStr(_)
    )
}

fn expr_is_fast_path_safe(
    expr: &Expr,
    fn_bodies: &HashMap<String, &[Expr]>,
    visiting: &mut HashSet<String>,
) -> bool {
    match expr {
        Expr::Ident(_) => true,
        Expr::Atom(op) => fast_path_op_allowed(op),
        Expr::List(list) => {
            let Some(first) = list.first() else {
                return true;
            };
            let Expr::Atom(op) = first else {
                return false;
            };
            if !fast_path_op_allowed(op) {
                return false;
            }
            if *op == Opcode::Call {
                let Some(Expr::Ident(fname)) = list.get(1) else {
                    return false;
                };
                if !visiting.contains(fname) {
                    let Some(fbody) = fn_bodies.get(fname) else {
                        return false;
                    };
                    visiting.insert(fname.clone());
                    let ok = fbody
                        .iter()
                        .all(|s| expr_is_fast_path_safe(s, fn_bodies, visiting));
                    visiting.remove(fname);
                    if !ok {
                        return false;
                    }
                }
            }
            list.iter()
                .all(|item| expr_is_fast_path_safe(item, fn_bodies, visiting))
        }
    }
}

pub(super) fn stmts_are_fast_path_safe(
    stmts: &[Expr],
    fn_bodies: &HashMap<String, &[Expr]>,
) -> bool {
    let mut visiting = HashSet::new();
    stmts
        .iter()
        .all(|s| expr_is_fast_path_safe(s, fn_bodies, &mut visiting))
}

pub(super) fn classify_serve_fast_path(
    body: &[Expr],
    fn_bodies: &HashMap<String, &[Expr]>,
) -> FastPathKind {
    let mut any_fast_route = false;
    let mut any_blocking_route = false;
    for item in body {
        if let Expr::List(list) = item {
            if list.len() >= 4 && list[0] == Expr::Atom(Opcode::Route) {
                if stmts_are_fast_path_safe(&list[3..], fn_bodies) {
                    any_fast_route = true;
                } else {
                    any_blocking_route = true;
                }
                continue;
            }
        }
        if !stmts_are_fast_path_safe(std::slice::from_ref(item), fn_bodies) {
            return FastPathKind::None;
        }
    }
    if !any_blocking_route {
        FastPathKind::AllInline
    } else if any_fast_route {
        FastPathKind::Selective
    } else {
        FastPathKind::None
    }
}

fn collect_idents_outside_node(expr: &Expr, skip_ptr: *const Expr, out: &mut HashSet<String>) {
    if std::ptr::eq(expr, skip_ptr) {
        return;
    }
    match expr {
        Expr::Ident(s) => {
            out.insert(s.clone());
        }
        Expr::List(list) => {
            if matches!(list.first(), Some(Expr::Atom(Opcode::Fn))) {
                return;
            }
            for item in list {
                collect_idents_outside_node(item, skip_ptr, out);
            }
        }
        Expr::Atom(_) => {}
    }
}

fn collect_loop_mutations(expr: &Expr, out: &mut HashSet<String>) {
    let Expr::List(list) = expr else {
        return;
    };
    let Some(first) = list.first() else {
        return;
    };
    match first {
        Expr::Atom(Opcode::Set) if list.len() >= 2 => {
            if let Expr::Ident(name) = &list[1] {
                out.insert(name.clone());
            }
        }
        Expr::Atom(
            Opcode::Push | Opcode::VSet | Opcode::MSet | Opcode::FieldSet | Opcode::MDel,
        ) if list.len() >= 2 => {
            if let Expr::Ident(name) = &list[1] {
                out.insert(name.clone());
            }
        }
        Expr::Atom(Opcode::For) if list.len() >= 2 => {
            if let Expr::Ident(name) = &list[1] {
                out.insert(name.clone());
            }
        }
        _ => {}
    }
    for item in list {
        collect_loop_mutations(item, out);
    }
}

fn expr_safe_for_loop_arena(
    expr: &Expr,
    assigned: &HashSet<String>,
    mutated: &HashSet<String>,
    ctx: &LoweringCtx,
) -> bool {
    match expr {
        Expr::Ident(s) => {
            if matches!(ctx.scope.get(s), Some(ValType::Int | ValType::Flt)) {
                return true;
            }
            !mutated.contains(s) || assigned.contains(s)
        }
        Expr::Atom(_) => true,
        Expr::List(list) => {
            let Some(first) = list.first() else {
                return true;
            };
            match first {
                Expr::Atom(Opcode::Thread | Opcode::Serve | Opcode::ServeTLS | Opcode::Try) => {
                    return false;
                }
                Expr::Atom(Opcode::Call)
                    if !ctx.structs.is_empty() || !ctx.promoted_globals.is_empty() =>
                {
                    return false;
                }
                Expr::Atom(
                    Opcode::Push | Opcode::VSet | Opcode::MSet | Opcode::FieldSet | Opcode::MDel,
                ) => {
                    if let Some(Expr::Ident(name)) = list.get(1) {
                        if !assigned.contains(name) {
                            return false;
                        }
                    } else {
                        return false;
                    }
                }
                Expr::Atom(Opcode::Set) => {
                    return false;
                }
                _ => {}
            }
            list.iter()
                .all(|item| expr_safe_for_loop_arena(item, assigned, mutated, ctx))
        }
    }
}

fn stmt_safe_for_loop_arena(
    stmt: &Expr,
    assigned: &mut HashSet<String>,
    mutated: &HashSet<String>,
    ctx: &LoweringCtx,
    top_level: bool,
) -> bool {
    let Expr::List(list) = stmt else {
        return expr_safe_for_loop_arena(stmt, assigned, mutated, ctx);
    };
    let Some(first) = list.first() else {
        return true;
    };
    if top_level {
        if let Expr::Atom(Opcode::Set) = first {
            if list.len() == 3 {
                if let Expr::Ident(name) = &list[1] {
                    if !expr_safe_for_loop_arena(&list[2], assigned, mutated, ctx) {
                        return false;
                    }
                    assigned.insert(name.clone());
                    return true;
                }
            }
            return false;
        }
    }
    match first {
        Expr::Atom(Opcode::If) if list.len() >= 3 => {
            if !expr_safe_for_loop_arena(&list[1], assigned, mutated, ctx) {
                return false;
            }
            let mut then_assigned = assigned.clone();
            if !stmt_safe_for_loop_arena(&list[2], &mut then_assigned, mutated, ctx, false) {
                return false;
            }
            if list.len() == 4 {
                let mut else_assigned = assigned.clone();
                if !stmt_safe_for_loop_arena(&list[3], &mut else_assigned, mutated, ctx, false) {
                    return false;
                }
            }
            true
        }
        Expr::Atom(Opcode::Set) => {
            if list.len() == 3 {
                if let Expr::Ident(name) = &list[1] {
                    if !expr_safe_for_loop_arena(&list[2], assigned, mutated, ctx) {
                        return false;
                    }
                    return matches!(ctx.scope.get(name), Some(ValType::Int | ValType::Flt))
                        || assigned.contains(name);
                }
            }
            false
        }
        Expr::Atom(Opcode::Do) if list.len() >= 2 => list[1..]
            .iter()
            .all(|s| stmt_safe_for_loop_arena(s, assigned, mutated, ctx, top_level)),
        Expr::Atom(Opcode::While) if list.len() >= 3 => {
            if !expr_safe_for_loop_arena(&list[1], assigned, mutated, ctx) {
                return false;
            }
            let mut inner_assigned = assigned.clone();
            list[2..]
                .iter()
                .all(|s| stmt_safe_for_loop_arena(s, &mut inner_assigned, mutated, ctx, true))
        }
        Expr::Atom(Opcode::For) if list.len() >= 5 => {
            if !expr_safe_for_loop_arena(&list[2], assigned, mutated, ctx)
                || !expr_safe_for_loop_arena(&list[3], assigned, mutated, ctx)
            {
                return false;
            }
            let mut inner_assigned = assigned.clone();
            list[4..]
                .iter()
                .all(|s| stmt_safe_for_loop_arena(s, &mut inner_assigned, mutated, ctx, true))
        }
        Expr::Atom(Opcode::Loop) if list.len() >= 2 => {
            let mut inner_assigned = assigned.clone();
            list[1..]
                .iter()
                .all(|s| stmt_safe_for_loop_arena(s, &mut inner_assigned, mutated, ctx, true))
        }
        _ => expr_safe_for_loop_arena(stmt, assigned, mutated, ctx),
    }
}

pub(super) fn loop_can_use_arena(
    loop_expr: &Expr,
    cond: Option<&Expr>,
    body: &[Expr],
    ctx: &LoweringCtx,
) -> bool {
    if !ctx.allow_scratch_reset || !ctx.in_main || ctx.loop_arena_active || ctx.loop_depth > 0 {
        return false;
    }
    let Some(enclosing) = ctx.enclosing_body else {
        return false;
    };
    let mut outside_vars = HashSet::new();
    let skip_ptr = loop_expr as *const Expr;
    for stmt in enclosing {
        collect_idents_outside_node(stmt, skip_ptr, &mut outside_vars);
    }
    let mut mutated = HashSet::new();
    for stmt in body {
        collect_loop_mutations(stmt, &mut mutated);
    }
    for name in &mutated {
        if ctx.promoted_globals.contains(name) || ctx.promoted_struct_globals.contains(name) {
            return false;
        }
        if !matches!(ctx.scope.get(name), Some(ValType::Int | ValType::Flt))
            && outside_vars.contains(name)
        {
            return false;
        }
    }
    let mut assigned = HashSet::new();
    if let Some(c) = cond {
        if !expr_safe_for_loop_arena(c, &assigned, &mutated, ctx) {
            return false;
        }
    }
    body.iter()
        .all(|stmt| stmt_safe_for_loop_arena(stmt, &mut assigned, &mutated, ctx, true))
}

fn expr_needs_scratch_reset(expr: &Expr) -> bool {
    match expr {
        Expr::Ident(_) | Expr::Atom(_) => false,
        Expr::List(list) => {
            let Some(first) = list.first() else {
                return false;
            };
            match first {
                Expr::Atom(
                    Opcode::Set
                    | Opcode::If
                    | Opcode::Do
                    | Opcode::While
                    | Opcode::For
                    | Opcode::Loop
                    | Opcode::Break
                    | Opcode::Continue
                    | Opcode::Add
                    | Opcode::Sub
                    | Opcode::Mul
                    | Opcode::Div
                    | Opcode::Mod
                    | Opcode::Eq
                    | Opcode::Neq
                    | Opcode::Lt
                    | Opcode::Lte
                    | Opcode::Gt
                    | Opcode::Gte
                    | Opcode::And
                    | Opcode::Or
                    | Opcode::Not
                    | Opcode::IntCast
                    | Opcode::VGet
                    | Opcode::VSet
                    | Opcode::VLen,
                ) => list[1..].iter().any(expr_needs_scratch_reset),
                _ => true,
            }
        }
    }
}

pub(super) fn loop_needs_scratch_reset(cond: Option<&Expr>, body: &[Expr]) -> bool {
    cond.is_some_and(expr_needs_scratch_reset) || body.iter().any(expr_needs_scratch_reset)
}
