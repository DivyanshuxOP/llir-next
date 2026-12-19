use super::*;
use std::fmt::Write as _;
use std::net::Ipv4Addr;

enum SimpleIntOperand<'a> {
    Ident(&'a str),
    Literal(i32),
}

enum SimpleFltOperand<'a> {
    Ident(&'a str),
    Literal(f64),
}

fn simple_int_operand<'a>(
    expr: &'a Expr,
    scope: &HashMap<String, ValType>,
) -> Result<Option<SimpleIntOperand<'a>>, CodegenError> {
    match expr {
        Expr::Ident(name) if scope.get(name) == Some(&ValType::Int) => {
            validate_ident(name)?;
            Ok(Some(SimpleIntOperand::Ident(name)))
        }
        Expr::Atom(Opcode::ConstI32(value)) => Ok(Some(SimpleIntOperand::Literal(*value))),
        _ => Ok(None),
    }
}

fn append_simple_int_operand(code: &mut String, operand: SimpleIntOperand<'_>) {
    match operand {
        SimpleIntOperand::Ident(name) => {
            code.push_str("llir_v_");
            code.push_str(name);
        }
        SimpleIntOperand::Literal(value) if value == i32::MIN => {
            code.push_str("(-2147483647 - 1)");
        }
        SimpleIntOperand::Literal(value) => {
            write!(code, "{}", value).expect("writing to a String cannot fail");
        }
    }
}

fn simple_flt_operand<'a>(
    expr: &'a Expr,
    scope: &HashMap<String, ValType>,
) -> Result<Option<SimpleFltOperand<'a>>, CodegenError> {
    match expr {
        Expr::Ident(name) if scope.get(name) == Some(&ValType::Flt) => {
            validate_ident(name)?;
            Ok(Some(SimpleFltOperand::Ident(name)))
        }
        Expr::Atom(Opcode::ConstF64(value)) => {
            if !value.is_finite() {
                return Err(CodegenError::CompileError(
                    "Non-finite floating-point literal is not allowed".to_string(),
                ));
            }
            Ok(Some(SimpleFltOperand::Literal(*value)))
        }
        _ => Ok(None),
    }
}

fn append_flt_literal(code: &mut String, value: f64) -> Result<(), CodegenError> {
    if !value.is_finite() {
        return Err(CodegenError::CompileError(
            "Non-finite floating-point literal is not allowed".to_string(),
        ));
    }
    let literal_start = code.len();
    write!(code, "{:?}", value).expect("writing to a String cannot fail");
    let literal = &code[literal_start..];
    if !literal.contains('.') && !literal.contains('e') && !literal.contains('E') {
        code.push_str(".0");
    }
    Ok(())
}

fn append_simple_flt_operand(
    code: &mut String,
    operand: SimpleFltOperand<'_>,
) -> Result<(), CodegenError> {
    match operand {
        SimpleFltOperand::Ident(name) => {
            code.push_str("llir_v_");
            code.push_str(name);
        }
        SimpleFltOperand::Literal(value) => append_flt_literal(code, value)?,
    }
    Ok(())
}

impl Compiler {
    pub(super) fn lower_try_arm(
        name: &str,
        ty: ValType,
        init_code: &str,
        body: &[Expr],
        ctx: &mut LoweringCtx,
        indent: usize,
        depth: usize,
    ) -> Result<String, CodegenError> {
        validate_ident(name)?;
        let parent_scope = (*ctx.scope).clone();
        let mut branch_scope = parent_scope.clone();
        let mut branch_locals = HashMap::new();
        branch_scope.insert(name.to_string(), ty);
        branch_locals.insert(name.to_string(), ty);
        for item in body {
            Self::collect_locals(
                item,
                ctx.fn_sigs,
                ctx.structs,
                &mut branch_scope,
                &mut branch_locals,
                depth + 1,
            )?;
        }
        let previous_scope = std::mem::replace(ctx.scope, branch_scope);
        let mut lowered = String::new();
        for (local, local_ty) in &branch_locals {
            lowered.push_str(&Self::emit_local_decl(local, *local_ty, indent + 4));
        }
        let cname = c_var_name(name);
        lowered.push_str(&format!(
            "{}{} = {};\n",
            " ".repeat(indent + 4),
            cname,
            init_code
        ));
        let body_result = (|| {
            let mut code = String::new();
            for item in body {
                Self::append_lowered_stmt(&mut code, item, ctx, indent + 4, depth + 1)?;
            }
            Ok::<String, CodegenError>(code)
        })();
        *ctx.scope = previous_scope;
        lowered.push_str(&body_result?);
        Ok(lowered)
    }

    pub(super) fn try_arm_parts<'a>(
        arm: &'a Expr,
        expected: &Opcode,
    ) -> Result<(&'a str, &'a [Expr]), CodegenError> {
        match arm {
            Expr::List(parts) if parts.len() >= 2 && parts[0] == Expr::Atom(expected.clone()) => {
                let name = match &parts[1] {
                    Expr::Ident(name) => name.as_str(),
                    _ => {
                        return Err(CodegenError::CompileError(
                            "Try arm binding must be an identifier".to_string(),
                        ))
                    }
                };
                Ok((name, &parts[2..]))
            }
            _ => Err(CodegenError::CompileError(
                "Try requires an (Ok name ...) arm and an (Err name ...) arm".to_string(),
            )),
        }
    }

    pub(super) fn emit_simple_set(
        expr: &Expr,
        ctx: &LoweringCtx,
        indent: usize,
        code: &mut String,
    ) -> Result<bool, CodegenError> {
        let Expr::List(list) = expr else {
            return Ok(false);
        };
        if list.len() != 3 || list.first() != Some(&Expr::Atom(Opcode::Set)) {
            return Ok(false);
        }
        let Expr::Ident(name) = &list[1] else {
            return Ok(false);
        };

        if let Expr::Atom(Opcode::ConstI32(value)) = &list[2] {
            validate_ident(name)?;
            let target_ty = ctx.scope.get(name).copied().unwrap_or(ValType::Int);
            if matches!(target_ty, ValType::Int | ValType::Flt) {
                code.reserve(indent + name.len() + 40);
                for _ in 0..indent {
                    code.push(' ');
                }
                write!(code, "llir_v_{} = ", name).expect("writing to a String cannot fail");
                if target_ty == ValType::Flt {
                    code.push_str("(double)(");
                }
                append_simple_int_operand(code, SimpleIntOperand::Literal(*value));
                if target_ty == ValType::Flt {
                    code.push(')');
                }
                code.push_str(";\n");
                return Ok(true);
            }
        }
        if let Expr::Atom(Opcode::ConstF64(value)) = &list[2] {
            validate_ident(name)?;
            if ctx.scope.get(name).copied().unwrap_or(ValType::Flt) == ValType::Flt {
                if !value.is_finite() {
                    return Err(CodegenError::CompileError(
                        "Non-finite floating-point literal is not allowed".to_string(),
                    ));
                }
                code.reserve(indent + name.len() + 40);
                for _ in 0..indent {
                    code.push(' ');
                }
                write!(code, "llir_v_{} = ", name).expect("writing to a String cannot fail");
                append_flt_literal(code, *value)?;
                code.push_str(";\n");
                return Ok(true);
            }
        }
        let Expr::List(arithmetic) = &list[2] else {
            return Ok(false);
        };
        if arithmetic.len() != 3 {
            return Ok(false);
        }
        let helper = match arithmetic.first() {
            Some(Expr::Atom(Opcode::Add)) => Some("llir_add"),
            Some(Expr::Atom(Opcode::Sub)) => Some("llir_sub"),
            Some(Expr::Atom(Opcode::Mul)) => Some("llir_mul"),
            Some(Expr::Atom(Opcode::Div)) => Some("llir_div"),
            Some(Expr::Atom(Opcode::Mod)) => Some("llir_mod"),
            _ => None,
        };
        let target_ty = ctx.scope.get(name).copied().unwrap_or(ValType::Int);
        if let Some(helper) = helper {
            validate_ident(name)?;
            if matches!(target_ty, ValType::Int | ValType::Flt) {
                let lhs = simple_int_operand(&arithmetic[1], ctx.scope)?;
                let rhs = simple_int_operand(&arithmetic[2], ctx.scope)?;
                if let (Some(lhs), Some(rhs)) = (lhs, rhs) {
                    code.reserve(indent + name.len() + 80);
                    for _ in 0..indent {
                        code.push(' ');
                    }
                    write!(code, "llir_v_{} = ", name).expect("writing to a String cannot fail");
                    if target_ty == ValType::Flt {
                        code.push_str("(double)(");
                    }
                    code.push_str(helper);
                    code.push('(');
                    append_simple_int_operand(code, lhs);
                    code.push_str(", ");
                    append_simple_int_operand(code, rhs);
                    code.push(')');
                    if target_ty == ValType::Flt {
                        code.push(')');
                    }
                    code.push_str(";\n");
                    return Ok(true);
                }
            }
        }
        let op = match arithmetic.first() {
            Some(Expr::Atom(Opcode::Add)) => Some(Opcode::Add),
            Some(Expr::Atom(Opcode::Sub)) => Some(Opcode::Sub),
            Some(Expr::Atom(Opcode::Mul)) => Some(Opcode::Mul),
            Some(Expr::Atom(Opcode::Div)) => Some(Opcode::Div),
            _ => None,
        };
        if let Some(op) = op {
            validate_ident(name)?;
            if ctx.scope.get(name) == Some(&ValType::Flt) {
                let lhs = simple_flt_operand(&arithmetic[1], ctx.scope)?;
                let rhs = simple_flt_operand(&arithmetic[2], ctx.scope)?;
                if let (Some(lhs), Some(rhs)) = (lhs, rhs) {
                    code.reserve(indent + name.len() + 96);
                    for _ in 0..indent {
                        code.push(' ');
                    }
                    write!(code, "llir_v_{} = ", name).expect("writing to a String cannot fail");
                    if op == Opcode::Div {
                        code.push_str("llir_fdiv((");
                        append_simple_flt_operand(code, lhs)?;
                        code.push_str("), (");
                        append_simple_flt_operand(code, rhs)?;
                        code.push_str("))");
                    } else {
                        code.push_str("((");
                        append_simple_flt_operand(code, lhs)?;
                        code.push_str(match op {
                            Opcode::Add => " + ",
                            Opcode::Sub => " - ",
                            Opcode::Mul => " * ",
                            _ => unreachable!(),
                        });
                        append_simple_flt_operand(code, rhs)?;
                        code.push_str("))");
                    }
                    code.push_str(";\n");
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub(super) fn append_lowered_stmt(
        output: &mut String,
        expr: &Expr,
        ctx: &mut LoweringCtx,
        indent: usize,
        depth: usize,
    ) -> Result<(), CodegenError> {
        if depth > MAX_CODEGEN_DEPTH {
            return Err(CodegenError::CompileError(
                "Maximum statement nesting depth exceeded".to_string(),
            ));
        }
        if Self::emit_simple_set(expr, ctx, indent, output)? {
            return Ok(());
        }
        output.push_str(&Self::lower_stmt(expr, ctx, indent, depth)?);
        Ok(())
    }

    pub(super) fn lower_stmt(
        expr: &Expr,
        ctx: &mut LoweringCtx,
        indent: usize,
        depth: usize,
    ) -> Result<String, CodegenError> {
        if depth > MAX_CODEGEN_DEPTH {
            return Err(CodegenError::CompileError(
                "Maximum statement nesting depth exceeded".to_string(),
            ));
        }
        let pad = " ".repeat(indent);
        match expr {
            Expr::Atom(Opcode::Ret) => {
                if let Some(ref lbl) = ctx.serve_done_label {
                    Ok(format!("{}{{ llir_handled = 1; goto {}; }}\n", pad, lbl))
                } else if ctx.in_main {
                    let leave = if ctx.loop_arena_active {
                        "llir_req_arena_leave(); "
                    } else {
                        ""
                    };
                    Ok(format!(
                        "{}{{ {}llir_exit_cleanup(llir_v_last, llir_v_client); return 0; }}\n",
                        pad, leave
                    ))
                } else {
                    Ok(Self::default_return_stmt(ctx.fn_ret_type, &pad))
                }
            }
            Expr::List(list) => {
                if list.is_empty() {
                    return Err(CodegenError::CompileError(
                        "Empty statement list ()".to_string(),
                    ));
                }
                match &list[0] {
                    Expr::Atom(Opcode::Struct | Opcode::Enum) => Ok(String::new()),
                    Expr::Atom(Opcode::Match) => {
                        if list.len() < 4 {
                            return Err(CodegenError::CompileError(
                                "Match expects (Match EnumName expr (Variant [binds...] body) ...)".to_string(),
                            ));
                        }
                        let ename = match &list[1] {
                            Expr::Ident(n) => n,
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "Match enum name must be an identifier".to_string(),
                                ))
                            }
                        };
                        let einfo = ctx.enums.get(ename).ok_or_else(|| {
                            CodegenError::CompileError(format!("Unknown Enum '{}'", ename))
                        })?;
                        let scrutinee = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        let scrutinee_map_code = match scrutinee.ty {
                            ValType::Dyn | ValType::Result => {
                                format!("(({}).tag == LLIR_VAL_MAP ? ({}).m : NULL)", scrutinee.code, scrutinee.code)
                            }
                            _ => scrutinee.code,
                        };
                        let tmp_id = *ctx.loop_idx;
                        *ctx.loop_idx += 1;
                        let tmp_map = format!("_llir_m_{}", tmp_id);
                        let tmp_tag = format!("_llir_mt_{}", tmp_id);
                        let mut s = format!(
                            "{}{{\n{}    LlirDynMap* {} = {};\n{}    int {} = llir_val_to_int(llir_dynmap_get({}, \"__tag\"));\n",
                            pad, pad, tmp_map, scrutinee_map_code, pad, tmp_tag, tmp_map
                        );
                        let mut covered = HashSet::new();
                        let mut has_else = false;
                        let mut first_arm = true;
                        for arm in &list[3..] {
                            let Expr::List(arm_items) = arm else {
                                return Err(CodegenError::CompileError(
                                    "Match arm must be a list".to_string(),
                                ));
                            };
                            if arm_items.len() < 2 {
                                return Err(CodegenError::CompileError(
                                    "Match arm requires a variant/Else and a body".to_string(),
                                ));
                            }
                            let arm_name = match &arm_items[0] {
                                Expr::Ident(n) => n.as_str(),
                                _ => {
                                    return Err(CodegenError::CompileError(
                                        "Match arm name must be a variant identifier or Else"
                                            .to_string(),
                                    ))
                                }
                            };
                            if arm_name == "Else" {
                                if has_else {
                                    return Err(CodegenError::CompileError(
                                        "Duplicate Else arm in Match".to_string(),
                                    ));
                                }
                                has_else = true;
                                if first_arm {
                                    s.push_str(&format!("{}    {{\n", pad));
                                } else {
                                    s.push_str(&format!("{}    else {{\n", pad));
                                }
                                Self::append_lowered_stmt(
                                    &mut s,
                                    &arm_items[1],
                                    ctx,
                                    indent + 8,
                                    depth + 1,
                                )?;
                                s.push_str(&format!("{}    }}\n", pad));
                                first_arm = false;
                                continue;
                            }
                            let vinfo = einfo.variants.get(arm_name).ok_or_else(|| {
                                CodegenError::CompileError(format!(
                                    "Unknown variant '{}' in Match on Enum '{}'",
                                    arm_name, ename
                                ))
                            })?;
                            if !covered.insert(arm_name.to_string()) {
                                return Err(CodegenError::CompileError(format!(
                                    "Duplicate Match arm '{}' for Enum '{}'",
                                    arm_name, ename
                                )));
                            }
                            let expected_len = 1 + vinfo.fields.len() + 1;
                            if arm_items.len() != expected_len {
                                return Err(CodegenError::CompileError(format!(
                                    "Match arm '{}.{}' expects {} binding(s) and 1 body",
                                    ename,
                                    arm_name,
                                    vinfo.fields.len()
                                )));
                            }
                            let kw = if first_arm { "if" } else { "else if" };
                            s.push_str(&format!("{}    {} ({} == {}) {{\n", pad, kw, tmp_tag, vinfo.tag));
                            let mut saved_vars: Vec<(String, Option<ValType>)> = Vec::new();
                            for (idx, ty) in vinfo.fields.iter().enumerate() {
                                let bname = match &arm_items[1 + idx] {
                                    Expr::Ident(n) => {
                                        validate_ident(n)?;
                                        n.clone()
                                    }
                                    _ => {
                                        return Err(CodegenError::CompileError(format!(
                                            "Match binding #{} must be an identifier",
                                            idx
                                        )))
                                    }
                                };
                                let extract = match ty {
                                    ValType::Int => format!("llir_val_to_int(llir_dynmap_get({}, \"{}\"))", tmp_map, idx),
                                    ValType::Flt => format!("llir_val_to_flt(llir_dynmap_get({}, \"{}\"))", tmp_map, idx),
                                    ValType::Str => format!("llir_val_to_str(llir_dynmap_get({}, \"{}\"))", tmp_map, idx),
                                    _ => format!("llir_dynmap_get({}, \"{}\")", tmp_map, idx),
                                };
                                s.push_str(&format!(
                                    "{}        {} llir_v_{} = {};\n",
                                    pad,
                                    ty.c_type(),
                                    bname,
                                    extract
                                ));
                                let prev = ctx.scope.insert(bname.clone(), *ty);
                                saved_vars.push((bname, prev));
                            }
                            Self::append_lowered_stmt(
                                &mut s,
                                &arm_items[1 + vinfo.fields.len()],
                                ctx,
                                indent + 8,
                                depth + 1,
                            )?;
                            for (bname, prev) in saved_vars {
                                match prev {
                                    Some(t) => {
                                        ctx.scope.insert(bname, t);
                                    }
                                    None => {
                                        ctx.scope.remove(&bname);
                                    }
                                }
                            }
                            s.push_str(&format!("{}    }}\n", pad));
                            first_arm = false;
                        }
                        if !has_else && covered.len() != einfo.variants.len() {
                            return Err(CodegenError::CompileError(format!(
                                "Non-exhaustive Match on Enum '{}' (cover all variants or add Else)",
                                ename
                            )));
                        }
                        s.push_str(&format!("{}}}\n", pad));
                        Ok(s)
                    }
                    Expr::Atom(Opcode::FieldSet) => {
                        if list.len() != 4 {
                            return Err(CodegenError::CompileError(
                                "FieldSet expects (FieldSet record field value)".to_string(),
                            ));
                        }
                        let record = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if (!ctx.in_main || ctx.workers_started)
                            && matches!(&list[1], Expr::Ident(name) if ctx.promoted_globals.contains(name))
                        {
                            return Err(CodegenError::CompileError(
                                "FieldSet cannot mutate a promoted global Struct after concurrent workers start"
                                    .to_string(),
                            ));
                        }
                        let (type_id, info) = match record.ty {
                            ValType::Struct(id) => (
                                id,
                                ctx.structs.values().find(|item| item.id == id).ok_or_else(
                                    || {
                                        CodegenError::CompileError(
                                            "Unknown Struct type".to_string(),
                                        )
                                    },
                                )?,
                            ),
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "FieldSet requires a typed Struct".to_string(),
                                ))
                            }
                        };
                        let field_name = match &list[2] {
                            Expr::Ident(field) => field,
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "FieldSet name must be an identifier".to_string(),
                                ))
                            }
                        };
                        let (index, field) = info
                            .fields
                            .iter()
                            .enumerate()
                            .find(|(_, field)| field.name == *field_name)
                            .ok_or_else(|| {
                                CodegenError::CompileError(format!(
                                    "Unknown field '{}' on Struct '{}'",
                                    field_name, info.name
                                ))
                            })?;
                        let same_field_self_assignment = field.ty == ValType::Str
                            && matches!(&list[1], Expr::Ident(_))
                            && matches!(
                                &list[3],
                                Expr::List(parts)
                                    if parts.len() == 3
                                        && parts[0] == Expr::Atom(Opcode::Field)
                                        && parts[1] == list[1]
                                        && parts[2] == list[2]
                            );
                        let value = if same_field_self_assignment {
                            format!("llir_struct_get({}, {}, {})", record.code, type_id, index)
                        } else {
                            let value = Self::lower_expr(&list[3], ctx, depth + 1)?;
                            if value.ty != field.ty
                                && !(field.ty == ValType::Flt && value.ty == ValType::Int)
                            {
                                return Err(CodegenError::CompileError(format!(
                                    "FieldSet {}.{} expects {:?}, got {:?}",
                                    info.name, field.name, field.ty, value.ty
                                )));
                            }
                            if field.ty == ValType::Flt && value.ty == ValType::Int {
                                format!("llir_val_flt((double)({}))", value.code)
                            } else {
                                expr_to_val_code(&value)?
                            }
                        };
                        Ok(format!(
                            "{}(void)llir_struct_set({}, {}, {}, {});\n",
                            pad, record.code, type_id, index, value
                        ))
                    }
                    Expr::Atom(Opcode::Ret) => {
                        if list.len() > 2 {
                            return Err(CodegenError::CompileError(
                                "Ret expects 0 or 1 operand".to_string(),
                            ));
                        }
                        if let Some(ref lbl) = ctx.serve_done_label {
                            return Ok(format!("{}{{ llir_handled = 1; goto {}; }}\n", pad, lbl));
                        }
                        if list.len() == 2 {
                            if let Expr::List(try_list) = &list[1] {
                                if try_list.first() == Some(&Expr::Atom(Opcode::Try)) {
                                    if try_list.len() != 2 {
                                        return Err(CodegenError::CompileError(
                                            "Try expression expects (Try expr)".to_string(),
                                        ));
                                    }
                                    if ctx.fn_ret_type != Some(ValType::Result) {
                                        return Err(CodegenError::CompileError(
                                            "Try is only allowed in a Fn declared with -> Result"
                                                .to_string(),
                                        ));
                                    }
                                    let res = Self::lower_expr(&try_list[1], ctx, depth + 1)?;
                                    if !matches!(res.ty, ValType::Result | ValType::Dyn) {
                                        return Err(CodegenError::CompileError(
                                            "Try expression expects Result or Dyn".to_string(),
                                        ));
                                    }
                                    let id = *ctx.loop_idx;
                                    *ctx.loop_idx += 1;
                                    let tmp = format!("_llir_try_ret_{}", id);
                                    let ret_expr = if ctx.loop_arena_active {
                                        format!("llir_result_leave_loop_arena({})", tmp)
                                    } else {
                                        tmp.clone()
                                    };
                                    return Ok(format!(
                                        "{}{{\n{}    LlirVal {} = {};\n{}    return {};\n{}}}\n",
                                        pad, pad, tmp, res.code, pad, ret_expr, pad
                                    ));
                                }
                            }
                            let val = Self::lower_expr(&list[1], ctx, depth + 1)?;
                            if ctx.in_main {
                                if val.ty != ValType::Int {
                                    return Err(CodegenError::CompileError(
                                        "Ret value in main must be Int".to_string(),
                                    ));
                                }
                                if matches!(&list[1], Expr::Atom(Opcode::ConstI32(_))) {
                                    let leave = if ctx.loop_arena_active {
                                        "llir_req_arena_leave(); "
                                    } else {
                                        ""
                                    };
                                    Ok(format!(
                                        "{}{{ {}llir_exit_cleanup(llir_v_last, llir_v_client); return {}; }}\n",
                                        pad, leave, val.code
                                    ))
                                } else {
                                    let leave = if ctx.loop_arena_active {
                                        "llir_req_arena_leave(); "
                                    } else {
                                        ""
                                    };
                                    Ok(format!(
                                        "{}{{ int _rv = {}; {}llir_exit_cleanup(llir_v_last, llir_v_client); return _rv; }}\n",
                                        pad, val.code, leave
                                    ))
                                }
                            } else {
                                let expected = ctx.fn_ret_type.unwrap_or(val.ty);
                                let ret_code = if expected == val.ty {
                                    val.code
                                } else if expected == ValType::Dyn {
                                    expr_to_val_code(&val)?
                                } else if expected == ValType::Flt && val.ty == ValType::Int {
                                    format!("(double)({})", val.code)
                                } else if expected == ValType::Str && val.ty == ValType::Dyn {
                                    format!("llir_val_to_str({})", val.code)
                                } else if expected == ValType::Int && val.ty == ValType::Dyn {
                                    format!("llir_val_to_int({})", val.code)
                                } else if expected == ValType::Void {
                                    return Ok(format!(
                                        "{}(void)({});\n{}return;\n",
                                        pad, val.code, pad
                                    ));
                                } else {
                                    return Err(CodegenError::CompileError(format!(
                                        "Ret type mismatch: expected {:?}, got {:?}",
                                        expected, val.ty
                                    )));
                                };
                                if expected == ValType::Result && ctx.loop_arena_active {
                                    Ok(format!(
                                        "{}return llir_result_leave_loop_arena({});\n",
                                        pad, ret_code
                                    ))
                                } else {
                                    Ok(format!("{}return {};\n", pad, ret_code))
                                }
                            }
                        } else if ctx.in_main {
                            let leave = if ctx.loop_arena_active {
                                "llir_req_arena_leave(); "
                            } else {
                                ""
                            };
                            Ok(format!(
                                "{}{{ {}llir_exit_cleanup(llir_v_last, llir_v_client); return 0; }}\n",
                                pad, leave
                            ))
                        } else {
                            Ok(Self::default_return_stmt(ctx.fn_ret_type, &pad))
                        }
                    }
                    Expr::Atom(Opcode::Do) => {
                        let mut s = String::new();
                        for item in &list[1..] {
                            Self::append_lowered_stmt(&mut s, item, ctx, indent, depth + 1)?;
                        }
                        Ok(s)
                    }
                    Expr::Atom(Opcode::Try) => {
                        if ctx.fn_ret_type != Some(ValType::Result) {
                            return Err(CodegenError::CompileError(
                                "Try is only allowed in a Fn declared with -> Result".to_string(),
                            ));
                        }
                        if list.len() == 2 {
                            let res = Self::lower_expr(&list[1], ctx, depth + 1)?;
                            if !matches!(res.ty, ValType::Result | ValType::Dyn) {
                                return Err(CodegenError::CompileError(
                                    "Try expression expects Result or Dyn".to_string(),
                                ));
                            }
                            let id = *ctx.loop_idx;
                            *ctx.loop_idx += 1;
                            let tmp = format!("_llir_try_stmt_{}", id);
                            let fail_ret = if ctx.loop_arena_active {
                                format!("llir_result_leave_loop_arena({})", tmp)
                            } else {
                                tmp.clone()
                            };
                            return Ok(format!(
                                "{}{{\n{}    LlirVal {} = {};\n{}    if (!llir_result_is_ok({})) {{ return {}; }}\n{}}}\n",
                                pad, pad, tmp, res.code, pad, tmp, fail_ret, pad
                            ));
                        }
                        if list.len() != 4 {
                            return Err(CodegenError::CompileError(
                                "Try expects (Try expr) or (Try expr (Ok name body...) (Err name body...))"
                                    .to_string(),
                            ));
                        }
                        let value = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if value.ty == ValType::Void {
                            return Err(CodegenError::CompileError(
                                "Try cannot evaluate a Void expression".to_string(),
                            ));
                        }
                        let (ok_name, ok_body) = Self::try_arm_parts(&list[2], &Opcode::Ok)?;
                        let (err_name, err_body) = Self::try_arm_parts(&list[3], &Opcode::Err)?;
                        validate_ident(ok_name)?;
                        validate_ident(err_name)?;
                        let id = *ctx.loop_idx;
                        *ctx.loop_idx += 1;
                        let temp = format!("_llir_try_value_{}", id);
                        let err_src = format!("_llir_try_error_src_{}", id);
                        let err_copy = format!("_llir_try_error_{}", id);
                        let mut code = format!(
                            "{}{{\n{}    llir_err_clr();\n{}    {} {} = {};\n{}    const char* {} = llir_err_get();\n{}    if (!{} || {}[0] == '\\0') {{\n",
                            pad, pad, pad, value.ty.c_type(), temp, value.code, pad, err_src, pad, err_src, err_src
                        );
                        let ok_init = temp.clone();
                        code.push_str(&Self::lower_try_arm(
                            ok_name,
                            value.ty,
                            &ok_init,
                            ok_body,
                            ctx,
                            indent + 4,
                            depth + 1,
                        )?);
                        code.push_str(&format!(
                            "{}    }} else {{\n{}        const char* {} = llir_scratch_strndup({}, llir_str_len({}));\n{}        llir_err_clr();\n",
                            pad, pad, err_copy, err_src, err_src, pad
                        ));
                        code.push_str(&Self::lower_try_arm(
                            err_name,
                            ValType::Str,
                            &err_copy,
                            err_body,
                            ctx,
                            indent + 4,
                            depth + 1,
                        )?);
                        code.push_str(&format!("{}    }}\n{}}}\n", pad, pad));
                        Ok(code)
                    }
                    Expr::Atom(Opcode::Set) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "Set expects (Set var expr)".to_string(),
                            ));
                        }
                        let var_name = match &list[1] {
                            Expr::Ident(s) => {
                                validate_ident(s)?;
                                s.clone()
                            }
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "Set target must be an identifier".to_string(),
                                ))
                            }
                        };
                        if matches!(ctx.scope.get(&var_name), None | Some(ValType::Str)) {
                            if let Expr::List(read) = &list[2] {
                                if matches!(
                                    read.first(),
                                    Some(Expr::Atom(Opcode::FileRead | Opcode::KVGet))
                                ) {
                                    let code = Self::lower_file_read(read, ctx, depth + 1, true)?;
                                    return Ok(format!(
                                        "{}llir_str_take_read(&{}, &{}, {});\n",
                                        pad,
                                        c_var_name(&var_name),
                                        c_own_name(&var_name),
                                        code
                                    ));
                                }
                            }
                        }
                        if let Expr::List(try_list) = &list[2] {
                            if try_list.first() == Some(&Expr::Atom(Opcode::Try)) {
                                if try_list.len() != 2 {
                                    return Err(CodegenError::CompileError(
                                        "Try expression expects (Try expr)".to_string(),
                                    ));
                                }
                                if ctx.fn_ret_type != Some(ValType::Result) {
                                    return Err(CodegenError::CompileError(
                                        "Try is only allowed in a Fn declared with -> Result"
                                            .to_string(),
                                    ));
                                }
                                let res = Self::lower_expr(&try_list[1], ctx, depth + 1)?;
                                if !matches!(res.ty, ValType::Result | ValType::Dyn) {
                                    return Err(CodegenError::CompileError(
                                        "Try expression expects Result or Dyn".to_string(),
                                    ));
                                }
                                let id = *ctx.loop_idx;
                                *ctx.loop_idx += 1;
                                let tmp = format!("_llir_try_set_{}", id);
                                let fail_ret = if ctx.loop_arena_active {
                                    format!("llir_result_leave_loop_arena({})", tmp)
                                } else {
                                    tmp.clone()
                                };
                                let target_ty = ctx.scope.get(&var_name).copied().unwrap_or(ValType::Dyn);
                                let ok_val = format!("llir_result_value({})", tmp);
                                let assign_stmt = if target_ty == ValType::Str {
                                    format!(
                                        "llir_str_assign(&{}, &{}, llir_val_to_str({}));",
                                        c_var_name(&var_name),
                                        c_own_name(&var_name),
                                        ok_val
                                    )
                                } else if target_ty == ValType::Int {
                                    format!("{} = llir_val_to_int({});", c_var_name(&var_name), ok_val)
                                } else if target_ty == ValType::Flt {
                                    format!("{} = llir_val_to_flt({});", c_var_name(&var_name), ok_val)
                                } else {
                                    format!("{} = {};", c_var_name(&var_name), ok_val)
                                };
                                return Ok(format!(
                                    "{}{{\n{}    LlirVal {} = {};\n{}    if (!llir_result_is_ok({})) {{ return {}; }}\n{}    {}\n{}}}\n",
                                    pad, pad, tmp, res.code, pad, tmp, fail_ret, pad, assign_stmt, pad
                                ));
                            }
                        }
                        let val = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        let target_ty = ctx.scope.get(&var_name).copied().unwrap_or(val.ty);
                        if matches!(target_ty, ValType::Struct(_))
                            && ctx.promoted_globals.contains(&var_name)
                            && !ctx.in_main
                        {
                            return Err(CodegenError::CompileError(format!(
                                "Cannot assign request-lifetime Struct '{}' to a global; initialize it before serving",
                                var_name
                            )));
                        }
                        if matches!(target_ty, ValType::Struct(_))
                            && ctx.promoted_globals.contains(&var_name)
                            && ctx.workers_started
                        {
                            return Err(CodegenError::CompileError(format!(
                                "Cannot replace promoted Struct '{}' after concurrent workers start",
                                var_name
                            )));
                        }
                        if target_ty == ValType::Str {
                            let cv = c_var_name(&var_name);
                            let co = c_own_name(&var_name);
                            let code = if val.ty == ValType::Str {
                                val.code
                            } else {
                                expr_to_str_code(&val)?
                            };
                            if matches!(&list[2], Expr::Atom(Opcode::ConstStr(_))) {
                                Ok(format!(
                                    "{}{{ if ({}) {{ llir_free({}); {} = NULL; }} {} = {}; }}\n",
                                    pad, co, co, co, cv, code
                                ))
                            } else {
                                Ok(format!(
                                    "{}llir_str_assign(&{}, &{}, {});\n",
                                    pad, cv, co, code
                                ))
                            }
                        } else if target_ty == ValType::Dyn {
                            let vc = expr_to_val_code(&val)?;
                            Ok(format!("{}{} = {};\n", pad, c_var_name(&var_name), vc))
                        } else if matches!(target_ty, ValType::Struct(_))
                            && ctx.promoted_globals.contains(&var_name)
                        {
                            Ok(format!(
                                "{}(void)llir_struct_global_assign(&{}, {});\n",
                                pad,
                                c_var_name(&var_name),
                                val.code
                            ))
                        } else if target_ty == ValType::Flt && val.ty == ValType::Int {
                            Ok(format!(
                                "{}{} = (double)({});\n",
                                pad,
                                c_var_name(&var_name),
                                val.code
                            ))
                        } else {
                            Ok(format!(
                                "{}{} = {};\n",
                                pad,
                                c_var_name(&var_name),
                                val.code
                            ))
                        }
                    }
                    Expr::Atom(Opcode::Arr) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "Arr expects (Arr name size)".to_string(),
                            ));
                        }
                        let arr_name = match &list[1] {
                            Expr::Ident(s) => {
                                validate_ident(s)?;
                                s
                            }
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "Arr name must be an identifier".to_string(),
                                ))
                            }
                        };
                        if let Expr::Atom(Opcode::ConstI32(sz)) = &list[2] {
                            if *sz <= 0 || *sz > MAX_STATIC_ARR_SIZE {
                                return Err(CodegenError::CompileError(format!(
                                    "Invalid Arr size {}: must be 1..={}",
                                    sz, MAX_STATIC_ARR_SIZE
                                )));
                            }
                        }
                        let size_val = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if size_val.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "Arr size must be Int".to_string(),
                            ));
                        }
                        Ok(format!(
                            "{}{} = llir_arr_new({});\n",
                            pad,
                            c_var_name(arr_name),
                            size_val.code
                        ))
                    }
                    Expr::Atom(Opcode::Put) => {
                        if list.len() != 4 {
                            return Err(CodegenError::CompileError(
                                "Put expects (Put arr idx val)".to_string(),
                            ));
                        }
                        let arr = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let idx = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        let val = Self::lower_expr(&list[3], ctx, depth + 1)?;
                        if arr.ty != ValType::Arr
                            || idx.ty != ValType::Int
                            || val.ty != ValType::Int
                        {
                            return Err(CodegenError::CompileError(
                                "Put requires Arr, Int index, and Int value".to_string(),
                            ));
                        }
                        Ok(format!(
                            "{}llir_arr_put({}, {}, {});\n",
                            pad, arr.code, idx.code, val.code
                        ))
                    }
                    Expr::Atom(Opcode::VecNew) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "Vec expects (Vec name)".to_string(),
                            ));
                        }
                        let name = match &list[1] {
                            Expr::Ident(s) => {
                                validate_ident(s)?;
                                s
                            }
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "Vec name must be identifier".to_string(),
                                ))
                            }
                        };
                        let ctor = if ctx.scope.get(name) == Some(&ValType::DynVec) {
                            "llir_dynvec_new()"
                        } else {
                            "llir_vec_new()"
                        };
                        Ok(format!("{}{} = {};\n", pad, c_var_name(name), ctor))
                    }
                    Expr::Atom(Opcode::SBPush) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "SBPush expects (SBPush buf s)".to_string(),
                            ));
                        }
                        let b = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let s = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if b.ty != ValType::Int || s.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "SBPush requires (Int, Str) operands".to_string(),
                            ));
                        }
                        Ok(format!("{}llir_sb_push({}, {});\n", pad, b.code, s.code))
                    }
                    Expr::Atom(Opcode::SBFree) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "SBFree expects (SBFree buf)".to_string(),
                            ));
                        }
                        let b = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if b.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "SBFree requires an Int handle".to_string(),
                            ));
                        }
                        Ok(format!("{}llir_sb_free({});\n", pad, b.code))
                    }
                    Expr::Atom(Opcode::Push) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "Push expects (Push vec val)".to_string(),
                            ));
                        }
                        let v = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let val = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if matches!(val.ty, ValType::Struct(_)) {
                            return Err(CodegenError::CompileError(
                                "Struct values cannot be nested in vectors".to_string(),
                            ));
                        }
                        match v.ty {
                            ValType::Vec => {
                                if val.ty != ValType::Int {
                                    return Err(CodegenError::CompileError(
                                        "Push onto Int Vec requires Int".to_string(),
                                    ));
                                }
                                Ok(format!(
                                    "{}llir_vec_push({}, (int64_t){});\n",
                                    pad, v.code, val.code
                                ))
                            }
                            ValType::DynVec => {
                                let vc = expr_to_val_code(&val)?;
                                Ok(format!("{}llir_dynvec_push({}, {});\n", pad, v.code, vc))
                            }
                            ValType::Dyn => {
                                let vc = expr_to_val_code(&val)?;
                                Ok(format!(
                                    "{}llir_dynvec_push(({}).v, {});\n",
                                    pad, v.code, vc
                                ))
                            }
                            _ => Err(CodegenError::CompileError(
                                "Push requires Vec or DynVec".to_string(),
                            )),
                        }
                    }
                    Expr::Atom(Opcode::VSet) => {
                        if list.len() != 4 {
                            return Err(CodegenError::CompileError(
                                "VSet expects (VSet vec idx val)".to_string(),
                            ));
                        }
                        let v = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let idx = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        let val = Self::lower_expr(&list[3], ctx, depth + 1)?;
                        if matches!(val.ty, ValType::Struct(_)) {
                            return Err(CodegenError::CompileError(
                                "Struct values cannot be nested in vectors".to_string(),
                            ));
                        }
                        if idx.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "VSet index must be Int".to_string(),
                            ));
                        }
                        match v.ty {
                            ValType::Vec => {
                                if val.ty != ValType::Int {
                                    return Err(CodegenError::CompileError(
                                        "VSet on Int Vec requires Int".to_string(),
                                    ));
                                }
                                Ok(format!(
                                    "{}llir_vec_set({}, llir_clamp_idx((int)({})), (int64_t){});\n",
                                    pad, v.code, idx.code, val.code
                                ))
                            }
                            ValType::DynVec => {
                                let vc = expr_to_val_code(&val)?;
                                Ok(format!(
                                    "{}llir_dynvec_set({}, llir_clamp_idx((int)({})), {});\n",
                                    pad, v.code, idx.code, vc
                                ))
                            }
                            _ => Err(CodegenError::CompileError(
                                "VSet requires Vec or DynVec".to_string(),
                            )),
                        }
                    }
                    Expr::Atom(Opcode::MapNew) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "Map expects (Map name)".to_string(),
                            ));
                        }
                        let name = match &list[1] {
                            Expr::Ident(s) => {
                                validate_ident(s)?;
                                s
                            }
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "Map name must be identifier".to_string(),
                                ))
                            }
                        };
                        let ctor = if ctx.scope.get(name) == Some(&ValType::DynMap) {
                            "llir_dynmap_new()"
                        } else {
                            "llir_map_new()"
                        };
                        Ok(format!("{}{} = {};\n", pad, c_var_name(name), ctor))
                    }
                    Expr::Atom(Opcode::MSet) => {
                        if list.len() != 4 {
                            return Err(CodegenError::CompileError(
                                "MSet expects (MSet map key val)".to_string(),
                            ));
                        }
                        let m = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let k = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        let v = Self::lower_expr(&list[3], ctx, depth + 1)?;
                        if k.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "MSet key must be Str".to_string(),
                            ));
                        }
                        if matches!(v.ty, ValType::Struct(_)) {
                            return Err(CodegenError::CompileError(
                                "Struct values cannot be nested in Maps".to_string(),
                            ));
                        }
                        match m.ty {
                            ValType::Map => {
                                if v.ty != ValType::Str {
                                    return Err(CodegenError::CompileError(
                                        "MSet on Str Map requires Str value".to_string(),
                                    ));
                                }
                                Ok(format!(
                                    "{}llir_map_set({}, {}, {});\n",
                                    pad, m.code, k.code, v.code
                                ))
                            }
                            ValType::DynMap => {
                                let vc = expr_to_val_code(&v)?;
                                Ok(format!(
                                    "{}llir_dynmap_set({}, {}, {});\n",
                                    pad, m.code, k.code, vc
                                ))
                            }
                            ValType::Dyn => {
                                let vc = expr_to_val_code(&v)?;
                                Ok(format!(
                                    "{}llir_dynmap_set(({}).m, {}, {});\n",
                                    pad, m.code, k.code, vc
                                ))
                            }
                            _ => Err(CodegenError::CompileError(
                                "MSet requires Map, DynMap, or Dyn".to_string(),
                            )),
                        }
                    }
                    Expr::Atom(Opcode::MDel) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "MDel expects (MDel map key)".to_string(),
                            ));
                        }
                        let m = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let k = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if k.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "MDel key must be Str".to_string(),
                            ));
                        }
                        match m.ty {
                            ValType::Map => {
                                Ok(format!("{}llir_map_del({}, {});\n", pad, m.code, k.code))
                            }
                            ValType::DynMap => {
                                Ok(format!("{}llir_dynmap_del({}, {});\n", pad, m.code, k.code))
                            }
                            ValType::Dyn => Ok(format!(
                                "{}llir_dynmap_del(({}).m, {});\n",
                                pad, m.code, k.code
                            )),
                            _ => Err(CodegenError::CompileError(
                                "MDel requires Map or DynMap".to_string(),
                            )),
                        }
                    }
                    Expr::Atom(Opcode::Each) => {
                        if list.len() < 4 {
                            return Err(CodegenError::CompileError(
                                "Each expects (Each var collection body...)".to_string(),
                            ));
                        }
                        let var_name = match &list[1] {
                            Expr::Ident(s) => {
                                validate_ident(s)?;
                                s.clone()
                            }
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "Each loop var must be identifier".to_string(),
                                ))
                            }
                        };
                        let col = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        let needs_scratch = loop_needs_scratch_reset(None, &list[3..]);
                        let use_arena = matches!(col.ty, ValType::Vec | ValType::DynVec | ValType::Dyn)
                            && needs_scratch
                            && loop_can_use_arena(expr, None, &list[3..], ctx);
                        *ctx.loop_idx += 1;
                        let lid = *ctx.loop_idx;
                        let mut s = format!("{}{{\n", pad);
                        let cv = c_var_name(&var_name);
                        if use_arena {
                            s.push_str(&format!("{}    llir_req_arena_enter();\n", pad));
                        }
                        match col.ty {
                            ValType::Vec => {
                                s.push_str(&format!(
                                    "{}    LlirVec* _lv_{} = {};\n{}    size_t _ll_{} = llir_vec_len(_lv_{});\n{}    for (size_t _li_{} = 0; _li_{} < _ll_{}; _li_{}++) {{\n{}        {} = (int)llir_vec_get(_lv_{}, _li_{});\n",
                                    pad, lid, col.code, pad, lid, lid, pad, lid, lid, lid, lid, pad, cv, lid, lid
                                ));
                            }
                            ValType::DynVec => {
                                s.push_str(&format!(
                                    "{}    LlirDynVec* _lv_{} = {};\n{}    size_t _ll_{} = llir_dynvec_len(_lv_{});\n{}    for (size_t _li_{} = 0; _li_{} < _ll_{}; _li_{}++) {{\n{}        {} = llir_dynvec_get(_lv_{}, _li_{});\n",
                                    pad, lid, col.code, pad, lid, lid, pad, lid, lid, lid, lid, pad, cv, lid, lid
                                ));
                            }
                            ValType::Dyn => {
                                s.push_str(&format!(
                                    "{}    LlirVal _lval_{} = {};\n{}    LlirDynVec* _lv_{} = (_lval_{}.tag == LLIR_VAL_VEC) ? _lval_{}.v : ((_lval_{}.tag == LLIR_VAL_MAP) ? llir_dynmap_keys(_lval_{}.m) : NULL);\n{}    size_t _ll_{} = llir_dynvec_len(_lv_{});\n{}    for (size_t _li_{} = 0; _li_{} < _ll_{}; _li_{}++) {{\n{}        {} = llir_dynvec_get(_lv_{}, _li_{});\n",
                                    pad, lid, col.code, pad, lid, lid, lid, lid, lid, pad, lid, lid, pad, lid, lid, lid, lid, pad, cv, lid, lid
                                ));
                            }
                            ValType::Map | ValType::DynMap => {
                                let keys_call = if col.ty == ValType::Map {
                                    format!("llir_map_keys({})", col.code)
                                } else {
                                    format!("llir_dynmap_keys({})", col.code)
                                };
                                s.push_str(&format!(
                                    "{}    LlirDynVec* _lv_{} = {};\n{}    size_t _ll_{} = llir_dynvec_len(_lv_{});\n{}    for (size_t _li_{} = 0; _li_{} < _ll_{}; _li_{}++) {{\n{}        llir_str_assign(&{}, &{}, llir_val_to_str(llir_dynvec_get(_lv_{}, _li_{})));\n",
                                    pad, lid, keys_call, pad, lid, lid, pad, lid, lid, lid, lid, pad, cv, c_own_name(&var_name), lid, lid
                                ));
                            }
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "Each requires Vec, DynVec, Map, DynMap, or Dyn".to_string(),
                                ))
                            }
                        }
                        ctx.loop_depth += 1;
                        let prev_arena = ctx.loop_arena_active;
                        if use_arena {
                            ctx.loop_arena_active = true;
                        }
                        for item in &list[3..] {
                            Self::append_lowered_stmt(&mut s, item, ctx, indent + 8, depth + 1)?;
                        }
                        ctx.loop_arena_active = prev_arena;
                        ctx.loop_depth -= 1;
                        if use_arena {
                            s.push_str(&format!("{}        llir_req_arena_reset();\n", pad));
                        }
                        s.push_str(&format!("{}    }}\n", pad));
                        if use_arena {
                            s.push_str(&format!("{}    llir_req_arena_leave();\n", pad));
                        }
                        s.push_str(&format!("{}}}\n", pad));
                        Ok(s)
                    }
                    Expr::Atom(
                        Opcode::Http
                        | Opcode::SQLExec
                        | Opcode::Sh
                        | Opcode::Mkdir
                        | Opcode::WSSend,
                    ) => {
                        let e = Self::lower_expr(expr, ctx, depth + 1)?;
                        Ok(format!("{}(void){};\n", pad, e.code))
                    }
                    Expr::Atom(Opcode::WSClose) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "WSClose expects (WSClose ws)".to_string(),
                            ));
                        }
                        let ws = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if ws.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "WSClose handle must be Int".to_string(),
                            ));
                        }
                        Ok(format!("{}llir_ws_close({});\n", pad, ws.code))
                    }
                    Expr::Atom(Opcode::Break) => {
                        if list.len() != 1 {
                            return Err(CodegenError::CompileError(
                                "Break takes no arguments".to_string(),
                            ));
                        }
                        if ctx.loop_depth == 0 {
                            return Err(CodegenError::CompileError(
                                "Break used outside loop".to_string(),
                            ));
                        }
                        let mut s = String::new();
                        if ctx.loop_arena_active {
                            s.push_str(&format!("{}llir_req_arena_leave();\n", pad));
                        }
                        if ctx.allow_scratch_reset {
                            s.push_str(&format!(
                                "{}llir_curr_req = NULL;\n{}llir_scratch_reset();\n",
                                pad, pad
                            ));
                        }
                        s.push_str(&format!("{}break;\n", pad));
                        Ok(s)
                    }
                    Expr::Atom(Opcode::Continue) => {
                        if list.len() != 1 {
                            return Err(CodegenError::CompileError(
                                "Continue takes no arguments".to_string(),
                            ));
                        }
                        if ctx.loop_depth == 0 {
                            return Err(CodegenError::CompileError(
                                "Continue used outside loop".to_string(),
                            ));
                        }
                        let mut s = String::new();
                        if ctx.loop_arena_active {
                            s.push_str(&format!("{}llir_req_arena_reset();\n", pad));
                        }
                        if ctx.allow_scratch_reset {
                            s.push_str(&format!(
                                "{}llir_curr_req = NULL;\n{}llir_scratch_reset();\n",
                                pad, pad
                            ));
                        }
                        s.push_str(&format!("{}continue;\n", pad));
                        Ok(s)
                    }
                    Expr::Atom(Opcode::SQL) => {
                        let e = Self::lower_expr(expr, ctx, depth + 1)?;
                        if ctx.standalone {
                            Ok(format!(
                                "{}printf(\"%s\", {}); fflush(stdout);\n",
                                pad, e.code
                            ))
                        } else {
                            Ok(format!("{}llir_print_str({});\n", pad, e.code))
                        }
                    }
                    Expr::Atom(Opcode::Call) => {
                        let e = Self::lower_expr(expr, ctx, depth + 1)?;
                        if e.ty == ValType::Result {
                            return Err(CodegenError::CompileError(
                                "Unused Result from Call; handle it with Set, Ret, Try, IsOk, ResultValue, ResultError, or UnwrapOr".to_string(),
                            ));
                        }
                        if e.ty == ValType::Void {
                            Ok(format!("{}{};\n", pad, e.code))
                        } else {
                            Ok(format!("{}(void){};\n", pad, e.code))
                        }
                    }
                    Expr::Atom(Opcode::RespHeader) => {
                        let e = Self::lower_expr(expr, ctx, depth + 1)?;
                        Ok(format!("{}(void){};\n", pad, e.code))
                    }
                    Expr::Atom(
                        Opcode::Drop
                        | Opcode::MutexLock
                        | Opcode::MutexUnlock
                        | Opcode::MutexDrop
                        | Opcode::ChanClose
                        | Opcode::ChanDrop
                        | Opcode::FFIClose
                        | Opcode::SdlPollQuit
                        | Opcode::SdlClear
                        | Opcode::SdlRect
                        | Opcode::SdlPresent
                        | Opcode::SdlClose
                        | Opcode::SdlText
                        | Opcode::SdlSetVsync,
                    ) => {
                        let e = Self::lower_expr(expr, ctx, depth + 1)?;
                        Ok(format!("{}(void){};\n", pad, e.code))
                    }
                    Expr::Atom(Opcode::WaitTasks) => {
                        if list.len() != 1 {
                            return Err(CodegenError::CompileError(
                                "WaitTasks takes no arguments".to_string(),
                            ));
                        }
                        Ok(format!("{}llir_wait_threads();\n", pad))
                    }
                    Expr::Atom(
                        Opcode::Ok
                        | Opcode::Fail
                        | Opcode::Result
                        | Opcode::UnwrapOr
                        | Opcode::Upgrade
                        | Opcode::ChanSend
                        | Opcode::ChanRecv
                        | Opcode::FFIOpen
                        | Opcode::FFISym
                        | Opcode::FFICall0
                        | Opcode::FFICall1
                        | Opcode::FFICall2
                        | Opcode::SdlOpen,
                    ) => Err(CodegenError::CompileError(
                        "Unused Result value; handle it with Set, Ret, Try, IsOk, ResultValue, ResultError, or UnwrapOr".to_string(),
                    )),
                    Expr::Atom(Opcode::ErrClr) => {
                        if list.len() != 1 {
                            return Err(CodegenError::CompileError(
                                "ErrClr takes no arguments".to_string(),
                            ));
                        }
                        Ok(format!("{}llir_err_clr();\n", pad))
                    }
                    Expr::Atom(Opcode::KVSet) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "KVSet expects (KVSet key val)".to_string(),
                            ));
                        }
                        if let Expr::Atom(Opcode::ConstStr(k)) = &list[1] {
                            validate_kv_literal(k)?;
                        }
                        let k = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let v = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if k.ty != ValType::Str || v.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "KVSet requires Str key and Str value".to_string(),
                            ));
                        }
                        Ok(format!("{}llir_kv_set({}, {});\n", pad, k.code, v.code))
                    }
                    Expr::Atom(Opcode::KVGet) => {
                        let e = Self::lower_expr(expr, ctx, depth + 1)?;
                        if ctx.standalone {
                            Ok(format!(
                                "{}printf(\"%s\", {}); fflush(stdout);\n",
                                pad, e.code
                            ))
                        } else {
                            Ok(format!("{}llir_print_str({});\n", pad, e.code))
                        }
                    }
                    Expr::Atom(Opcode::Exec) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "Exec expects (Exec cmd_str)".to_string(),
                            ));
                        }
                        let cmd = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if cmd.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "Exec requires a Str command".to_string(),
                            ));
                        }
                        Ok(format!(
                            "{}{{ int _llir_sys_rc = system({}); (void)_llir_sys_rc; }}\n",
                            pad, cmd.code
                        ))
                    }
                    Expr::Atom(Opcode::Print) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "P (Print) expects (P expr)".to_string(),
                            ));
                        }
                        let val = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        match val.ty {
                            ValType::Str => {
                                if ctx.standalone {
                                    Ok(format!(
                                        "{}printf(\"%s\", {}); fflush(stdout);\n",
                                        pad, val.code
                                    ))
                                } else {
                                    Ok(format!("{}llir_print_str({});\n", pad, val.code))
                                }
                            }
                            ValType::Int => {
                                if ctx.standalone {
                                    Ok(format!(
                                        "{}printf(\"%d\\n\", {}); fflush(stdout);\n",
                                        pad, val.code
                                    ))
                                } else {
                                    Ok(format!("{}llir_print_int({});\n", pad, val.code))
                                }
                            }
                            ValType::Flt => {
                                if ctx.standalone {
                                    Ok(format!(
                                        "{}printf(\"%.15g\\n\", {}); fflush(stdout);\n",
                                        pad, val.code
                                    ))
                                } else {
                                    Ok(format!("{}llir_print_flt({});\n", pad, val.code))
                                }
                            }
                            ValType::Dyn => {
                                if ctx.standalone {
                                    Ok(format!(
                                        "{}printf(\"%s\", llir_val_to_str({})); fflush(stdout);\n",
                                        pad, val.code
                                    ))
                                } else {
                                    Ok(format!(
                                        "{}llir_print_str(llir_val_to_str({}));\n",
                                        pad, val.code
                                    ))
                                }
                            }
                            _ => Err(CodegenError::CompileError(
                                "Print supports Int, Flt, Str, or Dyn expressions".to_string(),
                            )),
                        }
                    }
                    Expr::Atom(Opcode::FileWrite) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "FW expects (FW path content)".to_string(),
                            ));
                        }
                        let path = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let content = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if path.ty != ValType::Str || content.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "FW requires Str path and Str content".to_string(),
                            ));
                        }
                        Ok(format!(
                            "{}llir_write_file_str({}, {});\n",
                            pad, path.code, content.code
                        ))
                    }
                    Expr::Atom(Opcode::FileAppend) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "FA expects (FA path content)".to_string(),
                            ));
                        }
                        let path = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let content = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if path.ty != ValType::Str || content.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "FA requires Str path and Str content".to_string(),
                            ));
                        }
                        Ok(format!(
                            "{}llir_append_file_str({}, {});\n",
                            pad, path.code, content.code
                        ))
                    }
                    Expr::Atom(Opcode::FileRead) => {
                        let e = Self::lower_expr(expr, ctx, depth + 1)?;
                        if ctx.standalone {
                            Ok(format!(
                                "{}printf(\"%s\", {}); fflush(stdout);\n",
                                pad, e.code
                            ))
                        } else {
                            Ok(format!("{}llir_print_str({});\n", pad, e.code))
                        }
                    }
                    Expr::Atom(Opcode::MsgBox) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "Msg expects (Msg title body)".to_string(),
                            ));
                        }
                        let title = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let body = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if title.ty != ValType::Str || body.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "Msg requires Str title and Str body".to_string(),
                            ));
                        }
                        if ctx.standalone {
                            Ok(format!(
                                "{}#ifdef _WIN32\n{}MessageBoxA(NULL, {}, {}, MB_OK | MB_ICONINFORMATION);\n{}#else\n{}printf(\"[%s] %s\\n\", {}, {});\n{}#endif\n",
                                pad, pad, body.code, title.code, pad, pad, title.code, body.code, pad
                            ))
                        } else {
                            Ok(format!(
                                "{}llir_win_msg({}, {});\n",
                                pad, title.code, body.code
                            ))
                        }
                    }
                    Expr::Atom(Opcode::Win) => {
                        if list.len() < 4 {
                            return Err(CodegenError::CompileError(
                                "Win expects (Win title width height [widgets...])".to_string(),
                            ));
                        }
                        let title = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let width = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        let height = Self::lower_expr(&list[3], ctx, depth + 1)?;
                        if title.ty != ValType::Str
                            || width.ty != ValType::Int
                            || height.ty != ValType::Int
                        {
                            return Err(CodegenError::CompileError(
                                "Win requires Str title and Int width/height".to_string(),
                            ));
                        }
                        if list.len() > 4 {
                            let mut s = format!(
                                "{}if (llir_ui_win_open({}, {}, {}) == 0) {{\n",
                                pad, title.code, width.code, height.code
                            );
                            for item in &list[4..] {
                                Self::append_lowered_stmt(
                                    &mut s,
                                    item,
                                    ctx,
                                    indent + 4,
                                    depth + 1,
                                )?;
                            }
                            s.push_str(&format!("{}    llir_ui_run();\n{}}}\n", pad, pad));
                            Ok(s)
                        } else {
                            Ok(format!(
                                "{}llir_win_create({}, {}, {});\n",
                                pad, title.code, width.code, height.code
                            ))
                        }
                    }
                    Expr::Atom(Opcode::UILabel) => {
                        if list.len() == 6 {
                            let txt = Self::lower_expr(&list[1], ctx, depth + 1)?;
                            let x = Self::lower_expr(&list[2], ctx, depth + 1)?;
                            let y = Self::lower_expr(&list[3], ctx, depth + 1)?;
                            let w = Self::lower_expr(&list[4], ctx, depth + 1)?;
                            let h = Self::lower_expr(&list[5], ctx, depth + 1)?;
                            if txt.ty != ValType::Str
                                || x.ty != ValType::Int
                                || y.ty != ValType::Int
                                || w.ty != ValType::Int
                                || h.ty != ValType::Int
                            {
                                return Err(CodegenError::CompileError(
                                    "UILabel expects (UILabel text x y w h)".to_string(),
                                ));
                            }
                            Ok(format!(
                                "{}(void)llir_ui_ctrl(LLIR_UI_LABEL, {}, {}, {}, {}, {}, NULL);\n",
                                pad, txt.code, x.code, y.code, w.code, h.code
                            ))
                        } else if list.len() == 7 {
                            let vname = match &list[1] {
                                Expr::Ident(s) => {
                                    validate_ident(s)?;
                                    s
                                }
                                _ => {
                                    return Err(CodegenError::CompileError(
                                        "UILabel target must be identifier".to_string(),
                                    ))
                                }
                            };
                            let txt = Self::lower_expr(&list[2], ctx, depth + 1)?;
                            let x = Self::lower_expr(&list[3], ctx, depth + 1)?;
                            let y = Self::lower_expr(&list[4], ctx, depth + 1)?;
                            let w = Self::lower_expr(&list[5], ctx, depth + 1)?;
                            let h = Self::lower_expr(&list[6], ctx, depth + 1)?;
                            if txt.ty != ValType::Str
                                || x.ty != ValType::Int
                                || y.ty != ValType::Int
                                || w.ty != ValType::Int
                                || h.ty != ValType::Int
                            {
                                return Err(CodegenError::CompileError(
                                    "UILabel expects (UILabel var text x y w h)".to_string(),
                                ));
                            }
                            Ok(format!(
                                "{}{} = llir_ui_ctrl(LLIR_UI_LABEL, {}, {}, {}, {}, {}, NULL);\n",
                                pad,
                                c_var_name(vname),
                                txt.code,
                                x.code,
                                y.code,
                                w.code,
                                h.code
                            ))
                        } else {
                            Err(CodegenError::CompileError(
                                "UILabel expects (UILabel [var] text x y w h)".to_string(),
                            ))
                        }
                    }
                    Expr::Atom(op @ (Opcode::UIInput | Opcode::UIText)) => {
                        if list.len() != 7 {
                            return Err(CodegenError::CompileError(
                                "UIInput/UIText expect (Op var text x y w h)".to_string(),
                            ));
                        }
                        let vname = match &list[1] {
                            Expr::Ident(s) => {
                                validate_ident(s)?;
                                s
                            }
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "UIInput/UIText target must be identifier".to_string(),
                                ))
                            }
                        };
                        let txt = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        let x = Self::lower_expr(&list[3], ctx, depth + 1)?;
                        let y = Self::lower_expr(&list[4], ctx, depth + 1)?;
                        let w = Self::lower_expr(&list[5], ctx, depth + 1)?;
                        let h = Self::lower_expr(&list[6], ctx, depth + 1)?;
                        if txt.ty != ValType::Str
                            || x.ty != ValType::Int
                            || y.ty != ValType::Int
                            || w.ty != ValType::Int
                            || h.ty != ValType::Int
                        {
                            return Err(CodegenError::CompileError(
                                "UIInput/UIText expect Str text and Int coords".to_string(),
                            ));
                        }
                        let kind = if *op == Opcode::UIInput {
                            "LLIR_UI_INPUT"
                        } else {
                            "LLIR_UI_TEXT"
                        };
                        Ok(format!(
                            "{}{} = llir_ui_ctrl({}, {}, {}, {}, {}, {}, NULL);\n",
                            pad,
                            c_var_name(vname),
                            kind,
                            txt.code,
                            x.code,
                            y.code,
                            w.code,
                            h.code
                        ))
                    }
                    Expr::Atom(Opcode::UIButton) => {
                        if list.len() < 6 {
                            return Err(CodegenError::CompileError(
                                "UIButton expects (UIButton label x y w h body...)".to_string(),
                            ));
                        }
                        let lbl = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let x = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        let y = Self::lower_expr(&list[3], ctx, depth + 1)?;
                        let w = Self::lower_expr(&list[4], ctx, depth + 1)?;
                        let h = Self::lower_expr(&list[5], ctx, depth + 1)?;
                        if lbl.ty != ValType::Str
                            || x.ty != ValType::Int
                            || y.ty != ValType::Int
                            || w.ty != ValType::Int
                            || h.ty != ValType::Int
                        {
                            return Err(CodegenError::CompileError(
                                "UIButton expects Str label and Int coords".to_string(),
                            ));
                        }
                        let cb_ref = if list.len() > 6 {
                            *ctx.ui_cb_idx += 1;
                            format!("llir_ui_cb_{}", *ctx.ui_cb_idx)
                        } else {
                            "NULL".to_string()
                        };
                        Ok(format!(
                            "{}(void)llir_ui_ctrl(LLIR_UI_BUTTON, {}, {}, {}, {}, {}, {});\n",
                            pad, lbl.code, x.code, y.code, w.code, h.code, cb_ref
                        ))
                    }
                    Expr::Atom(Opcode::UICheck) => {
                        if list.len() < 8 {
                            return Err(CodegenError::CompileError(
                                "UICheck expects (UICheck var label checked x y w h [on_toggle...])".to_string(),
                            ));
                        }
                        let vname = match &list[1] {
                            Expr::Ident(s) => {
                                validate_ident(s)?;
                                s
                            }
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "UICheck target must be identifier".to_string(),
                                ))
                            }
                        };
                        let lbl = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        let chk = Self::lower_expr(&list[3], ctx, depth + 1)?;
                        let x = Self::lower_expr(&list[4], ctx, depth + 1)?;
                        let y = Self::lower_expr(&list[5], ctx, depth + 1)?;
                        let w = Self::lower_expr(&list[6], ctx, depth + 1)?;
                        let h = Self::lower_expr(&list[7], ctx, depth + 1)?;
                        if lbl.ty != ValType::Str
                            || chk.ty != ValType::Int
                            || x.ty != ValType::Int
                            || y.ty != ValType::Int
                            || w.ty != ValType::Int
                            || h.ty != ValType::Int
                        {
                            return Err(CodegenError::CompileError(
                                "UICheck expects Str label and Int checked/coords".to_string(),
                            ));
                        }
                        let cb_ref = if list.len() > 8 {
                            *ctx.ui_cb_idx += 1;
                            format!("llir_ui_cb_{}", *ctx.ui_cb_idx)
                        } else {
                            "NULL".to_string()
                        };
                        let cv = c_var_name(vname);
                        Ok(format!(
                            "{}{} = llir_ui_ctrl(LLIR_UI_CHECK, {}, {}, {}, {}, {}, {});\n{}if ({}) llir_ui_set_text({}, \"1\");\n",
                            pad, cv, lbl.code, x.code, y.code, w.code, h.code, cb_ref, pad, chk.code, cv
                        ))
                    }
                    Expr::Atom(Opcode::UIList) => {
                        if list.len() < 6 {
                            return Err(CodegenError::CompileError(
                                "UIList expects (UIList var x y w h [on_select...])".to_string(),
                            ));
                        }
                        let vname = match &list[1] {
                            Expr::Ident(s) => {
                                validate_ident(s)?;
                                s
                            }
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "UIList target must be identifier".to_string(),
                                ))
                            }
                        };
                        let x = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        let y = Self::lower_expr(&list[3], ctx, depth + 1)?;
                        let w = Self::lower_expr(&list[4], ctx, depth + 1)?;
                        let h = Self::lower_expr(&list[5], ctx, depth + 1)?;
                        if x.ty != ValType::Int
                            || y.ty != ValType::Int
                            || w.ty != ValType::Int
                            || h.ty != ValType::Int
                        {
                            return Err(CodegenError::CompileError(
                                "UIList expects Int coords".to_string(),
                            ));
                        }
                        let cb_ref = if list.len() > 6 {
                            *ctx.ui_cb_idx += 1;
                            format!("llir_ui_cb_{}", *ctx.ui_cb_idx)
                        } else {
                            "NULL".to_string()
                        };
                        Ok(format!(
                            "{}{} = llir_ui_ctrl(LLIR_UI_LIST, \"\", {}, {}, {}, {}, {});\n",
                            pad,
                            c_var_name(vname),
                            x.code,
                            y.code,
                            w.code,
                            h.code,
                            cb_ref
                        ))
                    }
                    Expr::Atom(Opcode::UISet) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "UISet expects (UISet widget value)".to_string(),
                            ));
                        }
                        let w = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let val = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if w.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "UISet widget must be Int".to_string(),
                            ));
                        }
                        let vc = expr_to_str_code(&val)?;
                        Ok(format!("{}llir_ui_set_text({}, {});\n", pad, w.code, vc))
                    }
                    Expr::Atom(Opcode::UIAdd) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "UIAdd expects (UIAdd widget value)".to_string(),
                            ));
                        }
                        let w = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let val = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if w.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "UIAdd widget must be Int".to_string(),
                            ));
                        }
                        let vc = expr_to_str_code(&val)?;
                        Ok(format!("{}llir_ui_list_add({}, {});\n", pad, w.code, vc))
                    }
                    Expr::Atom(Opcode::UIClear) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "UIClear expects (UIClear widget)".to_string(),
                            ));
                        }
                        let w = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if w.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "UIClear widget must be Int".to_string(),
                            ));
                        }
                        Ok(format!("{}llir_ui_clear({});\n", pad, w.code))
                    }
                    Expr::Atom(Opcode::UIEnable) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "UIEnable expects (UIEnable widget enabled)".to_string(),
                            ));
                        }
                        let w = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let en = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if w.ty != ValType::Int || en.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "UIEnable expects Int widget and Int flag".to_string(),
                            ));
                        }
                        Ok(format!("{}llir_ui_enable({}, {});\n", pad, w.code, en.code))
                    }
                    Expr::Atom(Opcode::Thread) => {
                        if list.len() < 2 {
                            return Err(CodegenError::CompileError(
                                "T (Thread) expects (T body...)".to_string(),
                            ));
                        }
                        *ctx.thread_idx += 1;
                        let tid = *ctx.thread_idx;
                        let freezes = Self::emit_promoted_struct_freezes(ctx, indent);
                        let spawn = format!("{}llir_thread_spawn(llir_thread_{});\n", pad, tid);
                        ctx.workers_started = true;
                        Ok(format!("{}{}", freezes, spawn))
                    }
                    Expr::Atom(Opcode::If) => {
                        if list.len() != 3 && list.len() != 4 {
                            return Err(CodegenError::CompileError(
                                "If expects (If cond then [else])".to_string(),
                            ));
                        }
                        let cond = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let ccode = expr_to_int_cond(&cond)?;
                        let mut s = format!("{}if ({}) {{\n", pad, ccode);
                        Self::append_lowered_stmt(&mut s, &list[2], ctx, indent + 4, depth + 1)?;
                        if list.len() == 4 {
                            s.push_str(&format!("{}}} else {{\n", pad));
                            Self::append_lowered_stmt(
                                &mut s,
                                &list[3],
                                ctx,
                                indent + 4,
                                depth + 1,
                            )?;
                        }
                        s.push_str(&format!("{}}}\n", pad));
                        Ok(s)
                    }
                    Expr::Atom(Opcode::While) => {
                        if list.len() < 3 {
                            return Err(CodegenError::CompileError(
                                "While expects (While cond body...)".to_string(),
                            ));
                        }
                        let cond = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let ccode = expr_to_int_cond(&cond)?;
                        let needs_scratch = loop_needs_scratch_reset(Some(&list[1]), &list[2..]);
                        let use_arena = needs_scratch && loop_can_use_arena(expr, Some(&list[1]), &list[2..], ctx);
                        let mut s = String::new();
                        if use_arena {
                            s.push_str(&format!("{}llir_req_arena_enter();\n", pad));
                        }
                        s.push_str(&format!("{}while ({}) {{\n", pad, ccode));
                        ctx.loop_depth += 1;
                        let prev_arena = ctx.loop_arena_active;
                        if use_arena {
                            ctx.loop_arena_active = true;
                        }
                        for item in &list[2..] {
                            Self::append_lowered_stmt(&mut s, item, ctx, indent + 4, depth + 1)?;
                        }
                        ctx.loop_arena_active = prev_arena;
                        ctx.loop_depth -= 1;
                        if use_arena {
                            s.push_str(&format!("{}    llir_req_arena_reset();\n", pad));
                        }
                        if ctx.allow_scratch_reset && needs_scratch {
                            s.push_str(&format!("{}    llir_curr_req = NULL;\n", pad));
                            s.push_str(&format!("{}    llir_scratch_reset();\n", pad));
                        }
                        s.push_str(&format!("{}}}\n", pad));
                        if use_arena {
                            s.push_str(&format!("{}llir_req_arena_leave();\n", pad));
                        }
                        Ok(s)
                    }
                    Expr::Atom(Opcode::For) => {
                        if list.len() < 5 {
                            return Err(CodegenError::CompileError(
                                "For expects (For var start end body...)".to_string(),
                            ));
                        }
                        let var_name = match &list[1] {
                            Expr::Ident(s) => {
                                validate_ident(s)?;
                                s.clone()
                            }
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "For loop var must be identifier".to_string(),
                                ))
                            }
                        };
                        let start_expr = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        let end_expr = Self::lower_expr(&list[3], ctx, depth + 1)?;
                        if start_expr.ty != ValType::Int || end_expr.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "For start and end must be Int".to_string(),
                            ));
                        }
                        *ctx.loop_idx += 1;
                        let lid = *ctx.loop_idx;
                        let cv = c_var_name(&var_name);
                        let needs_scratch = loop_needs_scratch_reset(None, &list[4..]);
                        let use_arena = needs_scratch && loop_can_use_arena(expr, None, &list[4..], ctx);
                        let mut s = format!(
                            "{}{{\n{}    int _fe_{} = {};\n",
                            pad, pad, lid, end_expr.code
                        );
                        if use_arena {
                            s.push_str(&format!("{}    llir_req_arena_enter();\n", pad));
                        }
                        s.push_str(&format!(
                            "{}    for ({} = {}; {} < _fe_{}; {}++) {{\n",
                            pad, cv, start_expr.code, cv, lid, cv
                        ));
                        ctx.loop_depth += 1;
                        let prev_arena = ctx.loop_arena_active;
                        if use_arena {
                            ctx.loop_arena_active = true;
                        }
                        for item in &list[4..] {
                            Self::append_lowered_stmt(&mut s, item, ctx, indent + 8, depth + 1)?;
                        }
                        ctx.loop_arena_active = prev_arena;
                        ctx.loop_depth -= 1;
                        if use_arena {
                            s.push_str(&format!("{}        llir_req_arena_reset();\n", pad));
                        }
                        if ctx.allow_scratch_reset && needs_scratch {
                            s.push_str(&format!("{}        llir_curr_req = NULL;\n", pad));
                            s.push_str(&format!("{}        llir_scratch_reset();\n", pad));
                        }
                        s.push_str(&format!("{}    }}\n", pad));
                        if use_arena {
                            s.push_str(&format!("{}    llir_req_arena_leave();\n", pad));
                        }
                        s.push_str(&format!("{}}}\n", pad));
                        Ok(s)
                    }
                    Expr::Atom(Opcode::Loop) => {
                        if list.len() < 2 {
                            return Err(CodegenError::CompileError(
                                "Loop expects (Loop body...)".to_string(),
                            ));
                        }
                        let needs_scratch = loop_needs_scratch_reset(None, &list[1..]);
                        let use_arena = needs_scratch && loop_can_use_arena(expr, None, &list[1..], ctx);
                        let mut s = String::new();
                        if use_arena {
                            s.push_str(&format!("{}llir_req_arena_enter();\n", pad));
                        }
                        s.push_str(&format!("{}while (1) {{\n", pad));
                        ctx.loop_depth += 1;
                        let prev_arena = ctx.loop_arena_active;
                        if use_arena {
                            ctx.loop_arena_active = true;
                        }
                        for item in &list[1..] {
                            Self::append_lowered_stmt(&mut s, item, ctx, indent + 4, depth + 1)?;
                        }
                        ctx.loop_arena_active = prev_arena;
                        ctx.loop_depth -= 1;
                        if use_arena {
                            s.push_str(&format!("{}    llir_req_arena_reset();\n", pad));
                        }
                        if ctx.allow_scratch_reset && needs_scratch {
                            s.push_str(&format!("{}    llir_curr_req = NULL;\n", pad));
                            s.push_str(&format!("{}    llir_scratch_reset();\n", pad));
                        }
                        s.push_str(&format!("{}}}\n", pad));
                        if use_arena {
                            s.push_str(&format!("{}llir_req_arena_leave();\n", pad));
                        }
                        Ok(s)
                    }
                    Expr::Atom(Opcode::Serve | Opcode::ServeTLS) => {
                        let is_tls = list[0] == Expr::Atom(Opcode::ServeTLS);
                        let min_len = if is_tls { 5 } else { 3 };
                        if list.len() < min_len {
                            return Err(CodegenError::CompileError(if is_tls {
                                "ServeTLS expects (ServeTLS [ip] port cert key routes...)"
                                    .to_string()
                            } else {
                                "Serve expects (Serve [ip] port routes...)".to_string()
                            }));
                        }
                        let first = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let (ip_code, port_expr, cert_idx) = if first.ty == ValType::Str {
                            let need = if is_tls { 6 } else { 4 };
                            if list.len() < need {
                                return Err(CodegenError::CompileError(if is_tls {
                                    "ServeTLS with IP expects (ServeTLS ip port cert key routes...)"
                                        .to_string()
                                } else {
                                    "Serve with IP expects (Serve ip port routes...)".to_string()
                                }));
                            }
                            if let Expr::Atom(Opcode::ConstStr(ip_lit)) = &list[1] {
                                ip_lit.parse::<Ipv4Addr>().map_err(|_| {
                                    CodegenError::CompileError(format!(
                                        "Invalid IPv4 address in Serve: '{}'",
                                        ip_lit
                                    ))
                                })?;
                            }
                            (first.code, &list[2], 3usize)
                        } else {
                            ("\"0.0.0.0\"".to_string(), &list[1], 2usize)
                        };
                        if let Expr::Atom(Opcode::ConstI32(p)) = port_expr {
                            if *p < 0 || *p > 65535 {
                                return Err(CodegenError::CompileError(format!(
                                    "Invalid Serve port {}: must be 0..=65535",
                                    p
                                )));
                            }
                        }
                        let port = Self::lower_expr(port_expr, ctx, depth + 1)?;
                        if port.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "Serve port must be Int".to_string(),
                            ));
                        }
                        *ctx.serve_idx += 1;
                        let sid = *ctx.serve_idx;
                        let mut s = format!("{}{{\n", pad);
                        s.push_str(&Self::emit_promoted_struct_freezes(ctx, indent + 4));
                        if is_tls {
                            let cert = Self::lower_expr(&list[cert_idx], ctx, depth + 1)?;
                            let key = Self::lower_expr(&list[cert_idx + 1], ctx, depth + 1)?;
                            if cert.ty != ValType::Str || key.ty != ValType::Str {
                                return Err(CodegenError::CompileError(
                                    "ServeTLS cert and key paths must be Str".to_string(),
                                ));
                            }
                            s.push_str(&format!(
                                "{}    g_llir_tls_srv_ctx_{} = llir_tls_srv_bind({}, {});\n",
                                pad, sid, cert.code, key.code
                            ));
                            s.push_str(&format!(
                                "{}    int _srv_{} = g_llir_tls_srv_ctx_{} ? llir_sock_serve_bind({}, {}) : -1;\n",
                                pad, sid, sid, ip_code, port.code
                            ));
                            s.push_str(&format!(
                                "{}    if (_srv_{} >= 0) llir_sock_serve_run_tls(_srv_{}, llir_serve_worker_{}, g_llir_tls_srv_ctx_{});\n",
                                pad, sid, sid, sid, sid
                            ));
                            s.push_str(&format!(
                                "{}    if (g_llir_tls_srv_ctx_{}) {{ llir_tls_srv_ctx_free(g_llir_tls_srv_ctx_{}); g_llir_tls_srv_ctx_{} = NULL; }}\n",
                                pad, sid, sid, sid
                            ));
                        } else {
                            s.push_str(&format!(
                                "{}    int _srv_{} = llir_sock_serve_bind({}, {});\n",
                                pad, sid, ip_code, port.code
                            ));
                            if ctx.serve_fast_ids.contains(&sid) {
                                s.push_str(&format!(
                                    "{}    if (_srv_{} >= 0) {{ llir_sock_serve_set_fast_handler(llir_serve_fast_{}); llir_sock_serve_run(_srv_{}, llir_serve_worker_{}); llir_sock_serve_set_fast_handler(NULL); }}\n",
                                    pad, sid, sid, sid, sid
                                ));
                            } else {
                                s.push_str(&format!(
                                    "{}    if (_srv_{} >= 0) llir_sock_serve_run(_srv_{}, llir_serve_worker_{});\n",
                                    pad, sid, sid, sid
                                ));
                            }
                        }
                        ctx.workers_started = true;
                        s.push_str(&format!("{}}}\n", pad));
                        Ok(s)
                    }
                    Expr::Atom(Opcode::Route) => {
                        if list.len() < 4 {
                            return Err(CodegenError::CompileError(
                                "Route expects (Route method pattern body...)".to_string(),
                            ));
                        }
                        let method = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let pat = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if method.ty != ValType::Str || pat.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "Route method and pattern must be Str".to_string(),
                            ));
                        }
                        Self::lower_route_body_block(
                            &format!(
                                "if (!llir_handled && llir_route_match(llir_curr_req, {}, {}))",
                                method.code, pat.code
                            ),
                            &list[3..],
                            ctx,
                            indent,
                            depth,
                            None,
                        )
                    }
                    Expr::Atom(Opcode::Sleep) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "Sleep expects (Sleep ms)".to_string(),
                            ));
                        }
                        let ms = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if ms.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "Sleep requires Int milliseconds".to_string(),
                            ));
                        }
                        Ok(format!("{}llir_sleep({});\n", pad, ms.code))
                    }
                    Expr::Atom(Opcode::Socket) => {
                        if list.len() != 1 {
                            return Err(CodegenError::CompileError(
                                "S (Socket) takes no arguments".to_string(),
                            ));
                        }
                        Ok(format!(
                            "{}llir_sock_close(llir_v_last);\n{}llir_v_last = llir_sock_create();\n",
                            pad, pad
                        ))
                    }
                    Expr::Atom(Opcode::Bind) => {
                        if list.len() != 4 {
                            return Err(CodegenError::CompileError(
                                "B (Bind) expects (B sock ip port)".to_string(),
                            ));
                        }
                        let sock = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if sock.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "Bind socket must be Int".to_string(),
                            ));
                        }
                        let ip_str = match &list[2] {
                            Expr::Atom(Opcode::ConstStr(s)) => {
                                s.parse::<Ipv4Addr>().map_err(|_| {
                                    CodegenError::CompileError(format!(
                                        "Invalid IPv4 address in Bind: '{}'",
                                        s
                                    ))
                                })?;
                                escape_c_string(s)?
                            }
                            _ => {
                                let e = Self::lower_expr(&list[2], ctx, depth + 1)?;
                                if e.ty != ValType::Str {
                                    return Err(CodegenError::CompileError(
                                        "Bind IP must be Str".to_string(),
                                    ));
                                }
                                e.code
                            }
                        };
                        if let Expr::Atom(Opcode::ConstI32(p)) = &list[3] {
                            if *p < 0 || *p > 65535 {
                                return Err(CodegenError::CompileError(format!(
                                    "Invalid Bind port {}: must be 0..=65535",
                                    p
                                )));
                            }
                        }
                        let port = Self::lower_expr(&list[3], ctx, depth + 1)?;
                        if port.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "Bind port must be Int".to_string(),
                            ));
                        }
                        if ctx.standalone {
                            let mut s = format!("{}{{\n", pad);
                            s.push_str(&format!("{}    int _bsock = {};\n", pad, sock.code));
                            s.push_str(&format!("{}    int _bport = {};\n", pad, port.code));
                            s.push_str(&format!(
                                "{}    if (_bsock >= 0 && _bport >= 0 && _bport <= 65535) {{\n",
                                pad
                            ));
                            s.push_str(&format!(
                                "{}        struct sockaddr_in addr = {{0}};\n",
                                pad
                            ));
                            s.push_str(&format!("{}        addr.sin_family = AF_INET;\n", pad));
                            s.push_str(&format!(
                                "{}        addr.sin_port = htons((uint16_t)_bport);\n",
                                pad
                            ));
                            s.push_str(&format!(
                                "{}        if (inet_pton(AF_INET, {}, &addr.sin_addr) == 1) {{\n",
                                pad, ip_str
                            ));
                            s.push_str(&format!(
                                "{}            if (bind(_bsock, (struct sockaddr*)&addr, sizeof(addr)) < 0) {{ fprintf(stderr, \"LLIR bind failed\\n\"); }}\n",
                                pad
                            ));
                            s.push_str(&format!("{}        }}\n", pad));
                            s.push_str(&format!("{}    }}\n", pad));
                            s.push_str(&format!("{}}}\n", pad));
                            Ok(s)
                        } else {
                            Ok(format!(
                                "{}llir_sock_bind({}, {}, {});\n",
                                pad, sock.code, ip_str, port.code
                            ))
                        }
                    }
                    Expr::Atom(Opcode::Listen) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "L (Listen) expects (L sock)".to_string(),
                            ));
                        }
                        let sock = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if sock.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "Listen socket must be Int".to_string(),
                            ));
                        }
                        Ok(format!("{}llir_sock_listen({});\n", pad, sock.code))
                    }
                    Expr::Atom(Opcode::Accept) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "A (Accept) expects (A sock var)".to_string(),
                            ));
                        }
                        let sock = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if sock.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "Accept socket must be Int".to_string(),
                            ));
                        }
                        let var_name = match &list[2] {
                            Expr::Ident(s) => {
                                validate_ident(s)?;
                                s
                            }
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "Accept target must be an identifier".to_string(),
                                ))
                            }
                        };
                        let cv = c_var_name(var_name);
                        Ok(format!(
                            "{}llir_sock_close({});\n{}{} = llir_sock_accept({});\n",
                            pad, cv, pad, cv, sock.code
                        ))
                    }
                    Expr::Atom(Opcode::Write) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "W (Write) expects (W sock str_data)".to_string(),
                            ));
                        }
                        let sock = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let data = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if sock.ty != ValType::Int || data.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "W (Write) requires Int socket and Str payload".to_string(),
                            ));
                        }
                        Ok(format!(
                            "{}llir_sock_write({}, {});\n",
                            pad, sock.code, data.code
                        ))
                    }
                    Expr::Atom(Opcode::ReadReq) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "ReadReq expects (ReadReq sock)".to_string(),
                            ));
                        }
                        let sock = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if sock.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "ReadReq requires Int socket".to_string(),
                            ));
                        }
                        Ok(format!(
                            "{}llir_curr_req = llir_sock_read_req({});\n{}llir_tls_set_req(llir_curr_req, {});\n",
                            pad, sock.code, pad, sock.code
                        ))
                    }
                    Expr::Atom(Opcode::Resp) => {
                        if list.len() == 5 {
                            let sock = Self::lower_expr(&list[1], ctx, depth + 1)?;
                            let status = Self::lower_expr(&list[2], ctx, depth + 1)?;
                            let ctype = Self::lower_expr(&list[3], ctx, depth + 1)?;
                            let body = Self::lower_expr(&list[4], ctx, depth + 1)?;
                            if sock.ty != ValType::Int
                                || status.ty != ValType::Int
                                || ctype.ty != ValType::Str
                            {
                                return Err(CodegenError::CompileError(
                                    "Resp requires (Int sock, Int status, Str content_type, Str/Dyn body)"
                                        .to_string(),
                                ));
                            }
                            let bcode = if body.ty == ValType::Str {
                                body.code
                            } else {
                                expr_to_str_code(&body)?
                            };
                            Ok(format!(
                                "{}llir_sock_resp({}, {}, {}, {});\n",
                                pad, sock.code, status.code, ctype.code, bcode
                            ))
                        } else if list.len() == 4 {
                            let status = Self::lower_expr(&list[1], ctx, depth + 1)?;
                            let ctype = Self::lower_expr(&list[2], ctx, depth + 1)?;
                            let body = Self::lower_expr(&list[3], ctx, depth + 1)?;
                            if status.ty != ValType::Int || ctype.ty != ValType::Str {
                                return Err(CodegenError::CompileError(
                                    "Resp requires (Resp status ctype body)".to_string(),
                                ));
                            }
                            let bcode = if body.ty == ValType::Str {
                                body.code
                            } else {
                                expr_to_str_code(&body)?
                            };
                            Ok(format!(
                                "{}llir_sock_resp(llir_tls_get_sock(), {}, {}, {});\n",
                                pad, status.code, ctype.code, bcode
                            ))
                        } else {
                            Err(CodegenError::CompileError(
                                "Resp expects (Resp [sock] status content_type body)".to_string(),
                            ))
                        }
                    }
                    Expr::Atom(Opcode::RespFile) => {
                        if !ctx.in_route {
                            return Err(CodegenError::CompileError(
                                "RespFile is only valid inside a Serve route".to_string(),
                            ));
                        }
                        if list.len() != 2 && list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "RespFile expects (RespFile path [ctype])".to_string(),
                            ));
                        }
                        let path = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if path.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "RespFile path must be Str".to_string(),
                            ));
                        }
                        if list.len() == 3 {
                            let ctype = Self::lower_expr(&list[2], ctx, depth + 1)?;
                            if ctype.ty != ValType::Str {
                                return Err(CodegenError::CompileError(
                                    "RespFile content-type must be Str".to_string(),
                                ));
                            }
                            Ok(format!(
                                "{}llir_sock_resp_file_type(llir_tls_get_sock(), {}, {});\n",
                                pad, path.code, ctype.code
                            ))
                        } else {
                            Ok(format!(
                                "{}llir_sock_resp_file(llir_tls_get_sock(), {});\n",
                                pad, path.code
                            ))
                        }
                    }
                    Expr::Atom(Opcode::Close) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "C (Close) expects (C sock)".to_string(),
                            ));
                        }
                        let sock = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if sock.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "Close requires Int socket".to_string(),
                            ));
                        }
                        Ok(format!("{}llir_sock_close({});\n", pad, sock.code))
                    }
                    other => Err(CodegenError::CompileError(format!(
                        "Unsupported statement opcode {:?}",
                        other
                    ))),
                }
            }
            _ => Err(CodegenError::CompileError(
                "Invalid top-level or statement atom".to_string(),
            )),
        }
    }
}
