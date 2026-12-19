use super::{CodegenError, Compiler, ServeWorkerItem, UiCbItem, MAX_CODEGEN_DEPTH};
use llir_syntax::ast::{Expr, Opcode};
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct CodegenFeatures {
    pub has_ui: bool,
    pub has_thread: bool,
    pub has_serve: bool,
    pub has_worker_launch: bool,
    pub needs_collection_reanalysis: bool,
}

impl CodegenFeatures {
    pub(super) fn scan(exprs: &[Expr]) -> Self {
        let mut features = Self::default();
        for expr in exprs {
            Self::scan_expr(expr, 0, &mut features);
        }
        features
    }

    fn scan_expr(expr: &Expr, depth: usize, features: &mut Self) {
        if depth > MAX_CODEGEN_DEPTH {
            return;
        }
        let Expr::List(list) = expr else {
            return;
        };
        let Some(Expr::Atom(op)) = list.first() else {
            for item in list {
                Self::scan_expr(item, depth + 1, features);
            }
            return;
        };
        match op {
            Opcode::UILabel
            | Opcode::UIInput
            | Opcode::UIText
            | Opcode::UIButton
            | Opcode::UICheck
            | Opcode::UIList
            | Opcode::UIGet
            | Opcode::UISet
            | Opcode::UIAdd
            | Opcode::UIClear
            | Opcode::UIEnable
            | Opcode::UIChecked => features.has_ui = true,
            Opcode::Win if list.len() > 4 => features.has_ui = true,
            Opcode::Thread => {
                features.has_thread = true;
                features.has_worker_launch = true;
            }
            Opcode::Serve | Opcode::ServeTLS => features.has_worker_launch = true,
            Opcode::VecNew | Opcode::Push | Opcode::VSet | Opcode::MapNew | Opcode::MSet => {
                features.needs_collection_reanalysis = true;
            }
            _ => {}
        }
        if matches!(op, Opcode::Serve | Opcode::ServeTLS) {
            features.has_serve = true;
        }
        for item in list {
            Self::scan_expr(item, depth + 1, features);
        }
    }
}

impl Compiler {
    pub(super) fn validate_worker_launch_context(
        expr: &Expr,
        in_fn: bool,
        in_loop: bool,
        in_worker: bool,
        depth: usize,
    ) -> Result<(), CodegenError> {
        if depth > MAX_CODEGEN_DEPTH {
            return Err(CodegenError::CompileError(
                "Maximum nesting depth exceeded".to_string(),
            ));
        }
        let Expr::List(list) = expr else {
            return Ok(());
        };
        if list.is_empty() || list[0] == Expr::Atom(Opcode::Fn) {
            return Ok(());
        }
        let is_thread = list[0] == Expr::Atom(Opcode::Thread);
        let is_serve = matches!(&list[0], Expr::Atom(Opcode::Serve | Opcode::ServeTLS));
        if is_thread || is_serve {
            if in_fn || in_loop || in_worker {
                return Err(CodegenError::CompileError(
                    "Thread, Serve, and ServeTLS cannot be started inside Fn bodies, loops, or worker bodies"
                        .to_string(),
                ));
            }
            for item in &list[1..] {
                Self::validate_worker_launch_context(item, false, false, true, depth + 1)?;
            }
            return Ok(());
        }
        let callback_body_start = match &list[0] {
            Expr::Atom(Opcode::UIButton) if list.len() > 6 => Some(6),
            Expr::Atom(Opcode::UICheck) if list.len() > 8 => Some(8),
            Expr::Atom(Opcode::UIList) if list.len() > 6 => Some(6),
            _ => None,
        };
        if let Some(callback_start) = callback_body_start {
            for (index, item) in list.iter().enumerate().skip(1) {
                Self::validate_worker_launch_context(
                    item,
                    in_fn || index >= callback_start,
                    in_loop,
                    in_worker,
                    depth + 1,
                )?;
            }
            return Ok(());
        }
        if list.first() == Some(&Expr::Atom(Opcode::Each)) {
            for (index, item) in list.iter().enumerate().skip(1) {
                Self::validate_worker_launch_context(
                    item,
                    in_fn,
                    in_loop || index >= 3,
                    in_worker,
                    depth + 1,
                )?;
            }
            return Ok(());
        }
        let is_loop = matches!(
            list.first(),
            Some(Expr::Atom(Opcode::While | Opcode::For | Opcode::Loop))
        );
        if is_loop {
            for item in list.iter().skip(1) {
                Self::validate_worker_launch_context(item, in_fn, true, in_worker, depth + 1)?;
            }
            return Ok(());
        }
        for item in list {
            Self::validate_worker_launch_context(item, in_fn, in_loop, in_worker, depth + 1)?;
        }
        Ok(())
    }

    pub(super) fn validate_try_struct_shadowing(
        expr: &Expr,
        promoted_struct_globals: &HashSet<String>,
        depth: usize,
    ) -> Result<(), CodegenError> {
        if depth > MAX_CODEGEN_DEPTH {
            return Err(CodegenError::CompileError(
                "Maximum nesting depth exceeded".to_string(),
            ));
        }
        let Expr::List(list) = expr else {
            return Ok(());
        };
        if list.first() == Some(&Expr::Atom(Opcode::Try)) {
            for arm in list.iter().skip(2) {
                if let Expr::List(parts) = arm {
                    if let Some(Expr::Ident(name)) = parts.get(1) {
                        if promoted_struct_globals.contains(name) {
                            return Err(CodegenError::CompileError(format!(
                                "Try binding '{}' cannot shadow a promoted global Struct",
                                name
                            )));
                        }
                    }
                }
            }
        }
        for item in list {
            Self::validate_try_struct_shadowing(item, promoted_struct_globals, depth + 1)?;
        }
        Ok(())
    }

    pub(super) fn collect_threads(
        expr: &Expr,
        threads: &mut Vec<Vec<Expr>>,
        depth: usize,
    ) -> Result<(), CodegenError> {
        if depth > MAX_CODEGEN_DEPTH {
            return Err(CodegenError::CompileError(
                "Maximum nesting depth exceeded".to_string(),
            ));
        }
        if let Expr::List(list) = expr {
            if list.is_empty() {
                return Ok(());
            }
            if list[0] == Expr::Atom(Opcode::Thread) {
                if list.len() < 2 {
                    return Err(CodegenError::CompileError(
                        "Malformed Thread: expected (T body...)".to_string(),
                    ));
                }
                threads.push(list[1..].to_vec());
                return Ok(());
            }
            for item in list {
                Self::collect_threads(item, threads, depth + 1)?;
            }
        }
        Ok(())
    }

    pub(super) fn collect_serves(
        expr: &Expr,
        serves: &mut Vec<ServeWorkerItem>,
        depth: usize,
    ) -> Result<(), CodegenError> {
        if depth > MAX_CODEGEN_DEPTH {
            return Err(CodegenError::CompileError(
                "Maximum nesting depth exceeded".to_string(),
            ));
        }
        if let Expr::List(list) = expr {
            if list.is_empty() {
                return Ok(());
            }
            if list[0] == Expr::Atom(Opcode::Serve) || list[0] == Expr::Atom(Opcode::ServeTLS) {
                let is_tls = list[0] == Expr::Atom(Opcode::ServeTLS);
                let min_len = if is_tls { 5 } else { 3 };
                if list.len() < min_len {
                    return Err(CodegenError::CompileError(if is_tls {
                        "ServeTLS expects (ServeTLS [ip] port cert key routes...)".to_string()
                    } else {
                        "Serve expects (Serve [ip] port routes...)".to_string()
                    }));
                }
                let first_is_ip = match &list[1] {
                    Expr::Atom(Opcode::ConstStr(_)) => true,
                    Expr::List(inner) => matches!(
                        inner.first(),
                        Some(Expr::Atom(
                            Opcode::Cat | Opcode::Env | Opcode::Trim | Opcode::Str
                        ))
                    ),
                    _ => false,
                };
                let body_start = match (is_tls, first_is_ip) {
                    (false, false) => 2,
                    (false, true) => {
                        if list.len() < 4 {
                            return Err(CodegenError::CompileError(
                                "Serve with IP expects (Serve ip port routes...)".to_string(),
                            ));
                        }
                        3
                    }
                    (true, false) => 4,
                    (true, true) => {
                        if list.len() < 6 {
                            return Err(CodegenError::CompileError(
                                "ServeTLS with IP expects (ServeTLS ip port cert key routes...)"
                                    .to_string(),
                            ));
                        }
                        5
                    }
                };
                let id = serves.len() + 1;
                serves.push(ServeWorkerItem {
                    id,
                    is_tls,
                    body: list[body_start..].to_vec(),
                });
                return Ok(());
            }
            for item in list {
                Self::collect_serves(item, serves, depth + 1)?;
            }
        }
        Ok(())
    }

    pub(super) fn collect_ui_cbs(
        expr: &Expr,
        cbs: &mut Vec<UiCbItem>,
        depth: usize,
    ) -> Result<(), CodegenError> {
        if depth > MAX_CODEGEN_DEPTH {
            return Err(CodegenError::CompileError(
                "Maximum nesting depth exceeded".to_string(),
            ));
        }
        if let Expr::List(list) = expr {
            if list.is_empty() {
                return Ok(());
            }
            match &list[0] {
                Expr::Atom(Opcode::UIButton) => {
                    if list.len() < 6 {
                        return Err(CodegenError::CompileError(
                            "UIButton expects (UIButton label x y w h body...)".to_string(),
                        ));
                    }
                    if list.len() > 6 {
                        let id = cbs.len() + 1;
                        cbs.push(UiCbItem {
                            id,
                            body: list[6..].to_vec(),
                            has_widget_arg: false,
                        });
                    }
                    return Ok(());
                }
                Expr::Atom(Opcode::UICheck) => {
                    if list.len() < 8 {
                        return Err(CodegenError::CompileError(
                            "UICheck expects (UICheck var label checked x y w h [on_toggle...])"
                                .to_string(),
                        ));
                    }
                    if list.len() > 8 {
                        let id = cbs.len() + 1;
                        cbs.push(UiCbItem {
                            id,
                            body: list[8..].to_vec(),
                            has_widget_arg: true,
                        });
                    }
                    return Ok(());
                }
                Expr::Atom(Opcode::UIList) => {
                    if list.len() < 6 {
                        return Err(CodegenError::CompileError(
                            "UIList expects (UIList var x y w h [on_select...])".to_string(),
                        ));
                    }
                    if list.len() > 6 {
                        let id = cbs.len() + 1;
                        cbs.push(UiCbItem {
                            id,
                            body: list[6..].to_vec(),
                            has_widget_arg: true,
                        });
                    }
                    return Ok(());
                }
                _ => {
                    for item in list {
                        Self::collect_ui_cbs(item, cbs, depth + 1)?;
                    }
                }
            }
        }
        Ok(())
    }
}
