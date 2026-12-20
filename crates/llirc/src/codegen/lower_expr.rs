use super::*;

impl Compiler {
    #[inline(never)]
    pub(super) fn lower_variant_expr(
        list: &[Expr],
        ctx: &LoweringCtx,
        depth: usize,
    ) -> Result<LoweredExpr, CodegenError> {
        if list.len() < 3 {
            return Err(CodegenError::CompileError(
                "Variant expects (Variant EnumName VariantName [args...])".to_string(),
            ));
        }
        let ename = match &list[1] {
            Expr::Ident(n) => n,
            _ => {
                return Err(CodegenError::CompileError(
                    "Variant enum name must be an identifier".to_string(),
                ))
            }
        };
        let vname = match &list[2] {
            Expr::Ident(n) => n,
            _ => {
                return Err(CodegenError::CompileError(
                    "Variant name must be an identifier".to_string(),
                ))
            }
        };
        let einfo = ctx
            .enums
            .get(ename)
            .ok_or_else(|| CodegenError::CompileError(format!("Unknown Enum '{}'", ename)))?;
        let vinfo = einfo.variants.get(vname).ok_or_else(|| {
            CodegenError::CompileError(format!("Unknown variant '{}' in Enum '{}'", vname, ename))
        })?;
        if list.len() - 3 != vinfo.fields.len() {
            return Err(CodegenError::CompileError(format!(
                "Variant '{}.{}' expects {} argument(s), got {}",
                ename,
                vname,
                vinfo.fields.len(),
                list.len() - 3
            )));
        }
        let mut args_code = Vec::with_capacity(vinfo.fields.len());
        for (arg_expr, expected_ty) in list[3..].iter().zip(&vinfo.fields) {
            let lowered = Self::lower_expr(arg_expr, ctx, depth + 1)?;
            if lowered.ty != *expected_ty
                && !matches!(expected_ty, ValType::Dyn)
                && !matches!(lowered.ty, ValType::Dyn)
            {
                return Err(CodegenError::CompileError(format!(
                    "Variant '{}.{}' expected {:?}, got {:?}",
                    ename, vname, expected_ty, lowered.ty
                )));
            }
            let code = if matches!(expected_ty, ValType::Dyn) {
                match lowered.ty {
                    ValType::Dyn | ValType::Result => lowered.code,
                    ValType::Int => format!("llir_val_int({})", lowered.code),
                    ValType::Flt => format!("llir_val_flt({})", lowered.code),
                    ValType::Str => format!("llir_val_str({})", lowered.code),
                    ValType::DynVec => format!("llir_val_vec({})", lowered.code),
                    ValType::DynMap | ValType::Struct(_) => {
                        format!("llir_val_map({})", lowered.code)
                    }
                    _ => lowered.code,
                }
            } else if matches!(lowered.ty, ValType::Dyn | ValType::Result) {
                match expected_ty {
                    ValType::Int => format!("llir_val_to_int({})", lowered.code),
                    ValType::Flt => format!("llir_val_to_flt({})", lowered.code),
                    ValType::Str => format!("llir_val_to_str({})", lowered.code),
                    _ => lowered.code,
                }
            } else {
                lowered.code
            };
            args_code.push(code);
        }
        Ok(LoweredExpr {
            code: format!("llir_enum_{}_{}({})", ename, vname, args_code.join(", ")),
            ty: ValType::DynMap,
        })
    }

    pub(super) fn lower_expr(
        expr: &Expr,
        ctx: &LoweringCtx,
        depth: usize,
    ) -> Result<LoweredExpr, CodegenError> {
        if depth > MAX_CODEGEN_DEPTH {
            return Err(CodegenError::CompileError(
                "Maximum expression nesting depth exceeded".to_string(),
            ));
        }
        let fn_sigs = ctx.fn_sigs;
        let scope = &*ctx.scope;
        match expr {
            Expr::Atom(Opcode::ConstI32(n)) => Ok(LoweredExpr {
                code: format_c_i32(*n),
                ty: ValType::Int,
            }),
            Expr::Atom(Opcode::ConstF64(f)) => Ok(LoweredExpr {
                code: format_c_f64(*f)?,
                ty: ValType::Flt,
            }),
            Expr::Atom(Opcode::ConstStr(s)) => Ok(LoweredExpr {
                code: escape_c_string(s)?,
                ty: ValType::Str,
            }),
            Expr::Ident(name) => {
                validate_ident(name)?;
                let ty = scope.get(name).copied().ok_or_else(|| {
                    CodegenError::CompileError(format!("Use of undeclared variable '{}'", name))
                })?;
                Ok(LoweredExpr {
                    code: c_var_name(name),
                    ty,
                })
            }
            Expr::List(list) => {
                if list.is_empty() {
                    return Err(CodegenError::CompileError(
                        "Empty expression list ()".to_string(),
                    ));
                }
                match &list[0] {
                    Expr::Atom(
                        op @ (Opcode::Add | Opcode::Sub | Opcode::Mul | Opcode::Div | Opcode::Mod),
                    ) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(format!(
                                "Arithmetic op {:?} expects 2 operands, got {}",
                                op,
                                list.len() - 1
                            )));
                        }
                        let lhs = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let rhs = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if *op != Opcode::Mod
                            && (lhs.ty == ValType::Flt || rhs.ty == ValType::Flt)
                            && (lhs.ty.is_numeric() || lhs.ty == ValType::Dyn)
                            && (rhs.ty.is_numeric() || rhs.ty == ValType::Dyn)
                        {
                            let lc = match lhs.ty {
                                ValType::Flt => lhs.code,
                                ValType::Int => format!("(double)({})", lhs.code),
                                ValType::Dyn => format!("llir_val_to_flt({})", lhs.code),
                                _ => unreachable!(),
                            };
                            let rc = match rhs.ty {
                                ValType::Flt => rhs.code,
                                ValType::Int => format!("(double)({})", rhs.code),
                                ValType::Dyn => format!("llir_val_to_flt({})", rhs.code),
                                _ => unreachable!(),
                            };
                            let c_code = match op {
                                Opcode::Add => format!("(({}) + ({}))", lc, rc),
                                Opcode::Sub => format!("(({}) - ({}))", lc, rc),
                                Opcode::Mul => format!("(({}) * ({}))", lc, rc),
                                Opcode::Div => format!("llir_fdiv(({}), ({}))", lc, rc),
                                _ => unreachable!(),
                            };
                            return Ok(LoweredExpr {
                                code: c_code,
                                ty: ValType::Flt,
                            });
                        }
                        if lhs.ty != ValType::Int || rhs.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "Arithmetic operators require numeric (Int/Flt) operands"
                                    .to_string(),
                            ));
                        }
                        let helper = match op {
                            Opcode::Add => "llir_add",
                            Opcode::Sub => "llir_sub",
                            Opcode::Mul => "llir_mul",
                            Opcode::Div => "llir_div",
                            Opcode::Mod => "llir_mod",
                            _ => unreachable!(),
                        };
                        Ok(LoweredExpr {
                            code: format!("{}({}, {})", helper, lhs.code, rhs.code),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(
                        op @ (Opcode::Eq
                        | Opcode::Neq
                        | Opcode::Lt
                        | Opcode::Lte
                        | Opcode::Gt
                        | Opcode::Gte),
                    ) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(format!(
                                "Comparison op {:?} expects 2 operands, got {}",
                                op,
                                list.len() - 1
                            )));
                        }
                        let lhs = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let rhs = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        let sym = match op {
                            Opcode::Eq => "==",
                            Opcode::Neq => "!=",
                            Opcode::Lt => "<",
                            Opcode::Lte => "<=",
                            Opcode::Gt => ">",
                            Opcode::Gte => ">=",
                            _ => unreachable!(),
                        };
                        if (lhs.ty.is_numeric() || lhs.ty == ValType::Dyn)
                            && (rhs.ty.is_numeric() || rhs.ty == ValType::Dyn)
                        {
                            if lhs.ty == ValType::Flt || rhs.ty == ValType::Flt {
                                let lc = if lhs.ty == ValType::Dyn {
                                    format!("llir_val_to_flt({})", lhs.code)
                                } else {
                                    format!("(double)({})", lhs.code)
                                };
                                let rc = if rhs.ty == ValType::Dyn {
                                    format!("llir_val_to_flt({})", rhs.code)
                                } else {
                                    format!("(double)({})", rhs.code)
                                };
                                return Ok(LoweredExpr {
                                    code: format!("({} {} {})", lc, sym, rc),
                                    ty: ValType::Int,
                                });
                            }
                            let lc = if lhs.ty == ValType::Dyn {
                                format!("llir_val_to_int({})", lhs.code)
                            } else {
                                lhs.code
                            };
                            let rc = if rhs.ty == ValType::Dyn {
                                format!("llir_val_to_int({})", rhs.code)
                            } else {
                                rhs.code
                            };
                            return Ok(LoweredExpr {
                                code: format!("({} {} {})", lc, sym, rc),
                                ty: ValType::Int,
                            });
                        }
                        Err(CodegenError::CompileError(
                            "Numeric comparison operators require numeric operands (use EqS for strings)"
                                .to_string(),
                        ))
                    }
                    Expr::Atom(op @ (Opcode::And | Opcode::Or)) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(format!(
                                "Logical op {:?} expects 2 operands",
                                op
                            )));
                        }
                        let lhs = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let rhs = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        let lc = expr_to_int_cond(&lhs)?;
                        let rc = expr_to_int_cond(&rhs)?;
                        let sym = if *op == Opcode::And { "&&" } else { "||" };
                        Ok(LoweredExpr {
                            code: format!("(({}) {} ({}))", lc, sym, rc),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::Not) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "Not expects 1 operand".to_string(),
                            ));
                        }
                        let arg = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let c = expr_to_int_cond(&arg)?;
                        Ok(LoweredExpr {
                            code: format!("(!({}))", c),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::If) if list.len() == 4 => {
                        let cond = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let ccode = expr_to_int_cond(&cond)?;
                        let t = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        let f = Self::lower_expr(&list[3], ctx, depth + 1)?;
                        if t.ty == f.ty {
                            return Ok(LoweredExpr {
                                code: format!("(({}) ? ({}) : ({}))", ccode, t.code, f.code),
                                ty: t.ty,
                            });
                        }
                        if t.ty.is_numeric() && f.ty.is_numeric() {
                            return Ok(LoweredExpr {
                                code: format!(
                                    "(({}) ? (double)({}) : (double)({}))",
                                    ccode, t.code, f.code
                                ),
                                ty: ValType::Flt,
                            });
                        }
                        let tv = expr_to_val_code(&t)?;
                        let fv = expr_to_val_code(&f)?;
                        Ok(LoweredExpr {
                            code: format!("(({}) ? ({}) : ({}))", ccode, tv, fv),
                            ty: ValType::Dyn,
                        })
                    }
                    Expr::Atom(Opcode::Get) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "Get expects (Get arr idx)".to_string(),
                            ));
                        }
                        let arr = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let idx = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if arr.ty != ValType::Arr || idx.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "Get requires an Arr and an Int index".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_arr_get({}, {})", arr.code, idx.code),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::Call) => {
                        if list.len() < 2 {
                            return Err(CodegenError::CompileError(
                                "Call requires a function name".to_string(),
                            ));
                        }
                        let fname = match &list[1] {
                            Expr::Ident(s) => {
                                validate_ident(s)?;
                                s.clone()
                            }
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "Call target must be a function identifier".to_string(),
                                ))
                            }
                        };
                        let sig = fn_sigs.get(&fname).ok_or_else(|| {
                            CodegenError::CompileError(format!(
                                "Call to undefined function '{}'",
                                fname
                            ))
                        })?;
                        if list.len() - 2 != sig.params.len() {
                            return Err(CodegenError::CompileError(format!(
                                "Function '{}' expects {} arguments, got {}",
                                fname,
                                sig.params.len(),
                                list.len() - 2
                            )));
                        }
                        let mut args = Vec::new();
                        for (arg_expr, (_, expected_ty)) in list[2..].iter().zip(&sig.params) {
                            let arg = Self::lower_expr(arg_expr, ctx, depth + 1)?;
                            let code = if arg.ty == *expected_ty {
                                arg.code
                            } else if *expected_ty == ValType::Dyn {
                                expr_to_val_code(&arg)?
                            } else if *expected_ty == ValType::Str && arg.ty == ValType::Dyn {
                                format!("llir_val_to_str({})", arg.code)
                            } else if *expected_ty == ValType::Int && arg.ty == ValType::Dyn {
                                format!("llir_val_to_int({})", arg.code)
                            } else if *expected_ty == ValType::Flt && arg.ty == ValType::Int {
                                format!("(double)({})", arg.code)
                            } else if *expected_ty == ValType::DynVec && arg.ty == ValType::Dyn {
                                format!("({}).v", arg.code)
                            } else if *expected_ty == ValType::DynMap && arg.ty == ValType::Dyn {
                                format!("({}).m", arg.code)
                            } else {
                                return Err(CodegenError::CompileError(format!(
                                    "Argument type mismatch calling '{}': expected {:?}, got {:?}",
                                    fname, expected_ty, arg.ty
                                )));
                            };
                            args.push(code);
                        }
                        Ok(LoweredExpr {
                            code: format!("{}({})", c_fn_name(&fname), args.join(", ")),
                            ty: sig.ret_type,
                        })
                    }
                    // String & Conversion Expressions
                    Expr::Atom(Opcode::Cat) => {
                        if list.len() < 3 {
                            return Err(CodegenError::CompileError(
                                "Cat expects at least 2 operands".to_string(),
                            ));
                        }
                        let mut parts = Vec::with_capacity(list.len() - 1);
                        for item in &list[1..] {
                            let part = Self::lower_expr(item, ctx, depth + 1)?;
                            match part.ty {
                                ValType::Str => parts.push(part.code),
                                ValType::Dyn => {
                                    parts.push(format!("llir_val_to_str({})", part.code))
                                }
                                _ => {
                                    return Err(CodegenError::CompileError(
                                        "Cat requires Str operands".to_string(),
                                    ))
                                }
                            }
                        }
                        let code = if parts.len() == 2 {
                            format!("llir_str_concat({}, {})", parts[0], parts[1])
                        } else {
                            format!(
                                "llir_str_concat_many({}, (const char*[]){{ {} }})",
                                parts.len(),
                                parts.join(", ")
                            )
                        };
                        Ok(LoweredExpr {
                            code,
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::Len) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "Len expects (Len str_or_vec)".to_string(),
                            ));
                        }
                        let s = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let code = match s.ty {
                            ValType::Str => format!("(int)llir_str_len({})", s.code),
                            ValType::Vec => format!("(int)llir_vec_len({})", s.code),
                            ValType::DynVec => format!("(int)llir_dynvec_len({})", s.code),
                            ValType::Dyn => format!("llir_val_len({})", s.code),
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "Len requires a Str, Vec, or Dyn operand".to_string(),
                                ))
                            }
                        };
                        Ok(LoweredExpr {
                            code,
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::EqS) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "EqS expects (EqS str1 str2)".to_string(),
                            ));
                        }
                        let a = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let b = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        let ac = if a.ty == ValType::Str {
                            a.code
                        } else if a.ty == ValType::Dyn {
                            format!("llir_val_to_str({})", a.code)
                        } else {
                            return Err(CodegenError::CompileError(
                                "EqS requires Str operands".to_string(),
                            ));
                        };
                        let bc = if b.ty == ValType::Str {
                            b.code
                        } else if b.ty == ValType::Dyn {
                            format!("llir_val_to_str({})", b.code)
                        } else {
                            return Err(CodegenError::CompileError(
                                "EqS requires Str operands".to_string(),
                            ));
                        };
                        Ok(LoweredExpr {
                            code: format!("llir_str_eq({}, {})", ac, bc),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::EqSCT) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "EqSCT expects (EqSCT str1 str2)".to_string(),
                            ));
                        }
                        let a = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let b = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if a.ty != ValType::Str || b.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "EqSCT requires Str operands".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_str_eq_ct({}, {})", a.code, b.code),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::Has) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "Has expects (Has haystack needle)".to_string(),
                            ));
                        }
                        let a = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let b = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if a.ty != ValType::Str || b.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "Has requires Str operands".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_str_contains({}, {})", a.code, b.code),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::Str) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "Str expects (Str expr)".to_string(),
                            ));
                        }
                        let v = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let code = expr_to_str_code(&v)?;
                        Ok(LoweredExpr {
                            code,
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::IntCast) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "Int expects (Int expr)".to_string(),
                            ));
                        }
                        let v = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let code = match v.ty {
                            ValType::Int => v.code,
                            ValType::Flt => format!("llir_flt_to_int({})", v.code),
                            ValType::Str => format!("llir_str_to_int({})", v.code),
                            ValType::Dyn => format!("llir_val_to_int({})", v.code),
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "Int requires Int, Flt, Str, or Dyn".to_string(),
                                ))
                            }
                        };
                        Ok(LoweredExpr {
                            code,
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::FltCast) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "Flt expects (Flt expr)".to_string(),
                            ));
                        }
                        let v = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let code = match v.ty {
                            ValType::Flt => v.code,
                            ValType::Int => format!("(double)({})", v.code),
                            ValType::Str => format!("llir_str_to_flt({})", v.code),
                            ValType::Dyn => format!("llir_val_to_flt({})", v.code),
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "Flt requires Int, Flt, Str, or Dyn".to_string(),
                                ))
                            }
                        };
                        Ok(LoweredExpr {
                            code,
                            ty: ValType::Flt,
                        })
                    }
                    Expr::Atom(Opcode::Round) => {
                        if list.len() != 2 && list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "Round expects (Round flt [digits])".to_string(),
                            ));
                        }
                        let v = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let vc = match v.ty {
                            ValType::Flt => v.code,
                            ValType::Int => format!("(double)({})", v.code),
                            ValType::Dyn => format!("llir_val_to_flt({})", v.code),
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "Round requires numeric value".to_string(),
                                ))
                            }
                        };
                        if list.len() == 3 {
                            let d = Self::lower_expr(&list[2], ctx, depth + 1)?;
                            if d.ty != ValType::Int {
                                return Err(CodegenError::CompileError(
                                    "Round digits must be Int".to_string(),
                                ));
                            }
                            Ok(LoweredExpr {
                                code: format!("llir_round_digits({}, {})", vc, d.code),
                                ty: ValType::Flt,
                            })
                        } else {
                            Ok(LoweredExpr {
                                code: format!("llir_round_int({})", vc),
                                ty: ValType::Int,
                            })
                        }
                    }
                    Expr::Atom(Opcode::SubStr) => {
                        if list.len() != 3 && list.len() != 4 {
                            return Err(CodegenError::CompileError(
                                "Sub expects (Sub str start [len])".to_string(),
                            ));
                        }
                        let s = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let st = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        let sc = if s.ty == ValType::Str {
                            s.code
                        } else {
                            expr_to_str_code(&s)?
                        };
                        if st.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "Sub start must be Int".to_string(),
                            ));
                        }
                        let lc = if list.len() == 4 {
                            let l = Self::lower_expr(&list[3], ctx, depth + 1)?;
                            if l.ty != ValType::Int {
                                return Err(CodegenError::CompileError(
                                    "Sub len must be Int".to_string(),
                                ));
                            }
                            l.code
                        } else {
                            "-1".to_string()
                        };
                        Ok(LoweredExpr {
                            code: format!("llir_str_sub({}, {}, {})", sc, st.code, lc),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::Idx) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "Idx expects (Idx str needle)".to_string(),
                            ));
                        }
                        let s = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let n = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if s.ty != ValType::Str || n.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "Idx requires Str operands".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_str_idx({}, {})", s.code, n.code),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::Starts | Opcode::Ends) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "Starts/Ends expect 2 Str operands".to_string(),
                            ));
                        }
                        let s = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let p = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if s.ty != ValType::Str || p.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "Starts/Ends require Str operands".to_string(),
                            ));
                        }
                        let f = if list[0] == Expr::Atom(Opcode::Starts) {
                            "llir_str_starts"
                        } else {
                            "llir_str_ends"
                        };
                        Ok(LoweredExpr {
                            code: format!("{}({}, {})", f, s.code, p.code),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::ByteAt) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "ByteAt expects (ByteAt s idx)".to_string(),
                            ));
                        }
                        let s = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let idx = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if s.ty != ValType::Str || idx.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "ByteAt requires (Str, Int) operands".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_byte_at({}, {})", s.code, idx.code),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::Chr) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "Chr expects 1 Int operand".to_string(),
                            ));
                        }
                        let c = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if c.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "Chr requires an Int operand".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_chr({})", c.code),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::SBNew) => {
                        if list.len() != 1 {
                            return Err(CodegenError::CompileError(
                                "SBNew expects 0 arguments".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: "llir_sb_new()".to_string(),
                            ty: ValType::Int,
                        })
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
                        Ok(LoweredExpr {
                            code: format!("llir_sb_push({}, {})", b.code, s.code),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::SBStr) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "SBStr expects (SBStr buf)".to_string(),
                            ));
                        }
                        let b = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if b.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "SBStr requires an Int handle".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_sb_str({})", b.code),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::SBLen) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "SBLen expects (SBLen buf)".to_string(),
                            ));
                        }
                        let b = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if b.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "SBLen requires an Int handle".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_sb_len({})", b.code),
                            ty: ValType::Int,
                        })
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
                        Ok(LoweredExpr {
                            code: format!("llir_sb_free({})", b.code),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(
                        op @ (Opcode::Trim
                        | Opcode::Lower
                        | Opcode::Upper
                        | Opcode::UrlEnc
                        | Opcode::UrlDec),
                    ) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(format!(
                                "{:?} expects 1 Str operand",
                                op
                            )));
                        }
                        let s = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let sc = if s.ty == ValType::Str {
                            s.code
                        } else {
                            expr_to_str_code(&s)?
                        };
                        let f = match op {
                            Opcode::Trim => "llir_str_trim",
                            Opcode::Lower => "llir_str_lower",
                            Opcode::Upper => "llir_str_upper",
                            Opcode::UrlEnc => "llir_url_encode",
                            Opcode::UrlDec => "llir_url_decode_form",
                            _ => unreachable!(),
                        };
                        Ok(LoweredExpr {
                            code: format!("{}({})", f, sc),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::Rep) => {
                        if list.len() != 4 {
                            return Err(CodegenError::CompileError(
                                "Rep expects (Rep str old new)".to_string(),
                            ));
                        }
                        let s = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let o = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        let n = Self::lower_expr(&list[3], ctx, depth + 1)?;
                        if s.ty != ValType::Str || o.ty != ValType::Str || n.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "Rep requires Str operands".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_str_replace({}, {}, {})", s.code, o.code, n.code),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::Split) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "Split expects (Split str sep)".to_string(),
                            ));
                        }
                        let s = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let sep = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if s.ty != ValType::Str || sep.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "Split requires Str operands".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_str_split({}, {})", s.code, sep.code),
                            ty: ValType::DynVec,
                        })
                    }
                    Expr::Atom(Opcode::Words) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "Words expects (Words str)".to_string(),
                            ));
                        }
                        let s = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if s.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "Words requires Str operand".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_str_words({})", s.code),
                            ty: ValType::DynVec,
                        })
                    }
                    Expr::Atom(Opcode::Join) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "Join expects (Join vec sep)".to_string(),
                            ));
                        }
                        let v = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let sep = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if sep.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "Join separator must be Str".to_string(),
                            ));
                        }
                        let vc = match v.ty {
                            ValType::DynVec => v.code,
                            ValType::Dyn => format!("({}).v", v.code),
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "Join requires DynVec or Dyn vector".to_string(),
                                ))
                            }
                        };
                        Ok(LoweredExpr {
                            code: format!("llir_str_join({}, {})", vc, sep.code),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::VecLit) => {
                        let mut parts = Vec::with_capacity(list.len());
                        parts.push((list.len() - 1).to_string());
                        for item in &list[1..] {
                            let e = Self::lower_expr(item, ctx, depth + 1)?;
                            if matches!(e.ty, ValType::Struct(_)) {
                                return Err(CodegenError::CompileError(
                                    "Struct values cannot be nested in Vec literals".to_string(),
                                ));
                            }
                            parts.push(expr_to_val_code(&e)?);
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_dynvec_of({})", parts.join(", ")),
                            ty: ValType::DynVec,
                        })
                    }
                    Expr::Atom(Opcode::MapLit) => {
                        if (list.len() - 1) % 2 != 0 {
                            return Err(CodegenError::CompileError(
                                "M expects alternating key value pairs: (M k1 v1 ...)".to_string(),
                            ));
                        }
                        let pairs = (list.len() - 1) / 2;
                        let mut args = Vec::with_capacity(1 + pairs * 2);
                        args.push(pairs.to_string());
                        for chunk in list[1..].as_chunks::<2>().0 {
                            let k = Self::lower_expr(&chunk[0], ctx, depth + 1)?;
                            if k.ty != ValType::Str {
                                return Err(CodegenError::CompileError(
                                    "M map literal keys must be Str".to_string(),
                                ));
                            }
                            let v = Self::lower_expr(&chunk[1], ctx, depth + 1)?;
                            if matches!(v.ty, ValType::Struct(_)) {
                                return Err(CodegenError::CompileError(
                                    "Struct values cannot be nested in Map literals".to_string(),
                                ));
                            }
                            args.push(k.code);
                            args.push(expr_to_val_code(&v)?);
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_dynmap_of({})", args.join(", ")),
                            ty: ValType::DynMap,
                        })
                    }
                    Expr::Atom(Opcode::VGet) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "VGet expects (VGet vec idx)".to_string(),
                            ));
                        }
                        let v = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let idx = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if idx.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "VGet index must be Int".to_string(),
                            ));
                        }
                        match v.ty {
                            ValType::Vec => Ok(LoweredExpr {
                                code: format!(
                                    "(int)llir_vec_get({}, llir_clamp_idx((int)({})))",
                                    v.code, idx.code
                                ),
                                ty: ValType::Int,
                            }),
                            ValType::DynVec => Ok(LoweredExpr {
                                code: format!(
                                    "llir_dynvec_get({}, llir_clamp_idx((int)({})))",
                                    v.code, idx.code
                                ),
                                ty: ValType::Dyn,
                            }),
                            ValType::Dyn => Ok(LoweredExpr {
                                code: format!(
                                    "llir_dynvec_get(({}).v, llir_clamp_idx((int)({})))",
                                    v.code, idx.code
                                ),
                                ty: ValType::Dyn,
                            }),
                            _ => Err(CodegenError::CompileError(
                                "VGet requires Vec, DynVec, or Dyn".to_string(),
                            )),
                        }
                    }
                    Expr::Atom(Opcode::VLen) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "VLen expects (VLen vec)".to_string(),
                            ));
                        }
                        if let Expr::List(inner_list) = &list[1] {
                            if inner_list.len() == 2
                                && matches!(inner_list[0], Expr::Atom(Opcode::Words))
                            {
                                let s = Self::lower_expr(&inner_list[1], ctx, depth + 1)?;
                                if s.ty != ValType::Str {
                                    return Err(CodegenError::CompileError(
                                        "Words requires Str operand".to_string(),
                                    ));
                                }
                                return Ok(LoweredExpr {
                                    code: format!("llir_str_word_count({})", s.code),
                                    ty: ValType::Int,
                                });
                            }
                        }
                        let v = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let code = match v.ty {
                            ValType::Vec => format!("(int)llir_vec_len({})", v.code),
                            ValType::DynVec => format!("(int)llir_dynvec_len({})", v.code),
                            ValType::Dyn => format!("(int)llir_dynvec_len(({}).v)", v.code),
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "VLen requires Vec or DynVec operand".to_string(),
                                ))
                            }
                        };
                        Ok(LoweredExpr {
                            code,
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::New) => {
                        if list.len() < 2 {
                            return Err(CodegenError::CompileError(
                                "New requires a Struct name".to_string(),
                            ));
                        }
                        let name = match &list[1] {
                            Expr::Ident(name) => name,
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "New requires a Struct identifier".to_string(),
                                ))
                            }
                        };
                        let info = ctx.structs.get(name).ok_or_else(|| {
                            CodegenError::CompileError(format!("Unknown Struct '{}'", name))
                        })?;
                        if list.len() != info.fields.len() + 2 {
                            return Err(CodegenError::CompileError(format!(
                                "New {} expects {} fields",
                                name,
                                info.fields.len()
                            )));
                        }
                        let mut values = Vec::with_capacity(info.fields.len());
                        let mut tags = Vec::with_capacity(info.fields.len());
                        for (arg, field) in list[2..].iter().zip(&info.fields) {
                            let value = Self::lower_expr(arg, ctx, depth + 1)?;
                            if value.ty != field.ty
                                && !(field.ty == ValType::Flt && value.ty == ValType::Int)
                            {
                                return Err(CodegenError::CompileError(format!(
                                    "New {} field '{}' expects {:?}, got {:?}",
                                    name, field.name, field.ty, value.ty
                                )));
                            }
                            let value = if field.ty == ValType::Flt && value.ty == ValType::Int {
                                format!("llir_val_flt((double)({}))", value.code)
                            } else {
                                expr_to_val_code(&value)?
                            };
                            values.push(value);
                            tags.push(match field.ty {
                                ValType::Int => "LLIR_VAL_INT",
                                ValType::Flt => "LLIR_VAL_FLT",
                                ValType::Str => "LLIR_VAL_STR",
                                _ => unreachable!(),
                            });
                        }
                        Ok(LoweredExpr {
                            code: format!(
                                "llir_struct_new({}, {}, (LlirVal[]){{ {} }}, (int[]){{ {} }})",
                                info.id,
                                info.fields.len(),
                                values.join(", "),
                                tags.join(", ")
                            ),
                            ty: ValType::Struct(info.id),
                        })
                    }
                    Expr::Atom(Opcode::Field) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "Field expects (Field record name)".to_string(),
                            ));
                        }
                        let record = Self::lower_expr(&list[1], ctx, depth + 1)?;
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
                                    "Field requires a typed Struct".to_string(),
                                ))
                            }
                        };
                        let field_name = match &list[2] {
                            Expr::Ident(field) => field,
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "Field name must be an identifier".to_string(),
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
                        let raw =
                            format!("llir_struct_get({}, {}, {})", record.code, type_id, index);
                        let (code, ty) = match field.ty {
                            ValType::Int => {
                                (format!("(int)llir_val_to_int({})", raw), ValType::Int)
                            }
                            ValType::Flt => (format!("llir_val_to_flt({})", raw), ValType::Flt),
                            ValType::Str => (
                                format!("llir_scratch_strdup(llir_val_to_str({}))", raw),
                                ValType::Str,
                            ),
                            _ => unreachable!(),
                        };
                        Ok(LoweredExpr { code, ty })
                    }
                    Expr::Atom(Opcode::MGet) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "MGet expects (MGet map key)".to_string(),
                            ));
                        }
                        let m = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let k = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if k.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "MGet key must be Str".to_string(),
                            ));
                        }
                        match m.ty {
                            ValType::Map => Ok(LoweredExpr {
                                code: format!("llir_map_get_safe({}, {})", m.code, k.code),
                                ty: ValType::Str,
                            }),
                            ValType::DynMap => Ok(LoweredExpr {
                                code: format!("llir_dynmap_get({}, {})", m.code, k.code),
                                ty: ValType::Dyn,
                            }),
                            ValType::Dyn => Ok(LoweredExpr {
                                code: format!("llir_val_get_path({}, {})", m.code, k.code),
                                ty: ValType::Dyn,
                            }),
                            _ => Err(CodegenError::CompileError(
                                "MGet requires Map, DynMap, or Dyn".to_string(),
                            )),
                        }
                    }
                    Expr::Atom(Opcode::MHas) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "MHas expects (MHas map key)".to_string(),
                            ));
                        }
                        let m = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let k = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if k.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "MHas key must be Str".to_string(),
                            ));
                        }
                        let code = match m.ty {
                            ValType::Map => format!("llir_map_has({}, {})", m.code, k.code),
                            ValType::DynMap => format!("llir_dynmap_has({}, {})", m.code, k.code),
                            ValType::Dyn => format!("llir_dynmap_has(({}).m, {})", m.code, k.code),
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "MHas requires Map, DynMap, or Dyn".to_string(),
                                ))
                            }
                        };
                        Ok(LoweredExpr {
                            code,
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::MKeys) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "MKeys expects (MKeys map)".to_string(),
                            ));
                        }
                        let m = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let code = match m.ty {
                            ValType::Map => format!("llir_map_keys({})", m.code),
                            ValType::DynMap => format!("llir_dynmap_keys({})", m.code),
                            ValType::Dyn => format!("llir_dynmap_keys(({}).m)", m.code),
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "MKeys requires Map, DynMap, or Dyn".to_string(),
                                ))
                            }
                        };
                        Ok(LoweredExpr {
                            code,
                            ty: ValType::DynVec,
                        })
                    }
                    Expr::Atom(Opcode::JGet) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "JGet expects (JGet json key)".to_string(),
                            ));
                        }
                        let j = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let k = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if k.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "JGet key must be Str".to_string(),
                            ));
                        }
                        let code = match j.ty {
                            ValType::Str => format!("llir_json_get_safe({}, {})", j.code, k.code),
                            ValType::Dyn => {
                                format!(
                                    "llir_val_to_str(llir_val_get_path({}, {}))",
                                    j.code, k.code
                                )
                            }
                            ValType::DynMap => format!(
                                "llir_val_to_str(llir_val_get_path(llir_val_map({}), {}))",
                                j.code, k.code
                            ),
                            ValType::DynVec => format!(
                                "llir_val_to_str(llir_val_get_path(llir_val_vec({}), {}))",
                                j.code, k.code
                            ),
                            ValType::Map => format!("llir_map_get_safe({}, {})", j.code, k.code),
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "JGet requires Str JSON or decoded Dyn value".to_string(),
                                ))
                            }
                        };
                        Ok(LoweredExpr {
                            code,
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::JPath) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "JPath expects (JPath val key)".to_string(),
                            ));
                        }
                        let j = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let k = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if k.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "JPath key must be Str".to_string(),
                            ));
                        }
                        let vc = if j.ty == ValType::Str {
                            format!("llir_json_decode({})", j.code)
                        } else {
                            expr_to_val_code(&j)?
                        };
                        Ok(LoweredExpr {
                            code: format!("llir_val_get_path({}, {})", vc, k.code),
                            ty: ValType::Dyn,
                        })
                    }
                    Expr::Atom(Opcode::JDec) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "JDec expects (JDec json_str)".to_string(),
                            ));
                        }
                        let j = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if j.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "JDec requires Str JSON".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_json_decode({})", j.code),
                            ty: ValType::Dyn,
                        })
                    }
                    Expr::Atom(Opcode::JEnc) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "JEnc expects (JEnc val)".to_string(),
                            ));
                        }
                        let v = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let code = match v.ty {
                            ValType::Map => format!("llir_json_encode_map({})", v.code),
                            ValType::Vec => format!("llir_json_encode_vec({})", v.code),
                            ValType::Struct(_) => {
                                return Err(CodegenError::CompileError(
                                    "JEnc does not support typed Struct values".to_string(),
                                ))
                            }
                            _ => format!("llir_json_encode_val({})", expr_to_val_code(&v)?),
                        };
                        Ok(LoweredExpr {
                            code,
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::KVGet | Opcode::FileRead) => Ok(LoweredExpr {
                        code: Self::lower_file_read(list, ctx, depth, false)?,
                        ty: ValType::Str,
                    }),
                    Expr::Atom(Opcode::Http) => {
                        if list.len() < 3 || list.len() > 5 {
                            return Err(CodegenError::CompileError(
                                "Http expects (Http method url [body [headers]])".to_string(),
                            ));
                        }
                        let m = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let u = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if m.ty != ValType::Str || u.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "Http method and url must be Str".to_string(),
                            ));
                        }
                        let b_code = if list.len() >= 4 {
                            let b = Self::lower_expr(&list[3], ctx, depth + 1)?;
                            if b.ty != ValType::Str {
                                return Err(CodegenError::CompileError(
                                    "Http payload must be Str".to_string(),
                                ));
                            }
                            b.code
                        } else {
                            "\"\"".to_string()
                        };
                        if list.len() == 5 {
                            let h = Self::lower_expr(&list[4], ctx, depth + 1)?;
                            let (hm, dhm, hs) = match h.ty {
                                ValType::Map => (h.code, "NULL".to_string(), "NULL".to_string()),
                                ValType::DynMap => ("NULL".to_string(), h.code, "NULL".to_string()),
                                ValType::Dyn => (
                                    "NULL".to_string(),
                                    format!("({}).m", h.code),
                                    "NULL".to_string(),
                                ),
                                ValType::Str => ("NULL".to_string(), "NULL".to_string(), h.code),
                                _ => {
                                    return Err(CodegenError::CompileError(
                                        "Http headers must be Map, DynMap, or Str".to_string(),
                                    ))
                                }
                            };
                            Ok(LoweredExpr {
                                code: format!(
                                    "llir_http_exec_ex({}, {}, {}, {}, {}, {})",
                                    m.code, u.code, b_code, hm, dhm, hs
                                ),
                                ty: ValType::Str,
                            })
                        } else {
                            Ok(LoweredExpr {
                                code: format!(
                                    "llir_http_exec_ex({}, {}, {}, NULL, NULL, NULL)",
                                    m.code, u.code, b_code
                                ),
                                ty: ValType::Str,
                            })
                        }
                    }
                    Expr::Atom(Opcode::HttpStatus) => {
                        if list.len() != 1 {
                            return Err(CodegenError::CompileError(
                                "HttpStatus takes no arguments".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: "llir_http_status()".to_string(),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::ArgCount) => {
                        if list.len() != 1 {
                            return Err(CodegenError::CompileError(
                                "ArgCount takes no arguments".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: "llir_arg_count()".to_string(),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::ArgGet) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "ArgGet expects (ArgGet index)".to_string(),
                            ));
                        }
                        let idx = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if idx.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "ArgGet index must be Int".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_arg_get({})", idx.code),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::ReqId) => {
                        if list.len() != 1 {
                            return Err(CodegenError::CompileError(
                                "ReqId takes no arguments".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: "llir_tls_get_req_id()".to_string(),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::RespHeader) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "RespHeader expects (RespHeader name value)".to_string(),
                            ));
                        }
                        let name = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let value = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if name.ty != ValType::Str || value.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "RespHeader name and value must be Str".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_sock_resp_header({}, {})", name.code, value.code),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::HttpRespHeader) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "HttpRespHeader expects (HttpRespHeader name)".to_string(),
                            ));
                        }
                        let name = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if name.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "HttpRespHeader name must be Str".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_http_resp_header({})", name.code),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::HttpHeader) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "HttpHeader expects (HttpHeader name)".to_string(),
                            ));
                        }
                        let name = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if name.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "HttpHeader name must be Str".to_string(),
                            ));
                        }
                        let req_arg = if ctx.has_curr_req {
                            "llir_curr_req"
                        } else {
                            "NULL"
                        };
                        Ok(LoweredExpr {
                            code: format!("llir_req_header({}, {})", req_arg, name.code),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::SQL) => {
                        if list.len() < 3 {
                            return Err(CodegenError::CompileError(
                                "SQL expects (SQL db_path query [params...])".to_string(),
                            ));
                        }
                        let db = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let q = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if db.ty != ValType::Str || q.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "SQL db_path and query must be Str".to_string(),
                            ));
                        }
                        if list.len() == 3 {
                            Ok(LoweredExpr {
                                code: format!("llir_sql_exec({}, {})", db.code, q.code),
                                ty: ValType::Str,
                            })
                        } else {
                            let mut binds = Vec::new();
                            for item in &list[3..] {
                                let p = Self::lower_expr(item, ctx, depth + 1)?;
                                binds.push(Self::sql_bind_expr(&p)?);
                            }
                            Ok(LoweredExpr {
                                code: format!(
                                    "llir_sql_exec_params({}, {}, {}, (LlirSqlBind[]){{ {} }})",
                                    db.code,
                                    q.code,
                                    binds.len(),
                                    binds.join(", ")
                                ),
                                ty: ValType::Str,
                            })
                        }
                    }
                    Expr::Atom(Opcode::SQLExec) => {
                        if list.len() < 3 {
                            return Err(CodegenError::CompileError(
                                "SQLExec expects (SQLExec db_path query [params...])".to_string(),
                            ));
                        }
                        let db = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let q = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if db.ty != ValType::Str || q.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "SQLExec db_path and query must be Str".to_string(),
                            ));
                        }
                        if list.len() == 3 {
                            Ok(LoweredExpr {
                                code: format!(
                                    "llir_sql_stmt_params({}, {}, 0, NULL)",
                                    db.code, q.code
                                ),
                                ty: ValType::Int,
                            })
                        } else {
                            let mut binds = Vec::new();
                            for item in &list[3..] {
                                let p = Self::lower_expr(item, ctx, depth + 1)?;
                                binds.push(Self::sql_bind_expr(&p)?);
                            }
                            Ok(LoweredExpr {
                                code: format!(
                                    "llir_sql_stmt_params({}, {}, {}, (LlirSqlBind[]){{ {} }})",
                                    db.code,
                                    q.code,
                                    binds.len(),
                                    binds.join(", ")
                                ),
                                ty: ValType::Int,
                            })
                        }
                    }
                    Expr::Atom(Opcode::SQLId) => {
                        if list.len() > 2 {
                            return Err(CodegenError::CompileError(
                                "SQLId expects (SQLId [db])".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: "llir_sql_last_id()".to_string(),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::SQLTxBegin) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "SQLTxBegin expects (SQLTxBegin db_path)".to_string(),
                            ));
                        }
                        let db = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if db.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "SQLTxBegin db_path must be Str".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_sql_tx_begin({})", db.code),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::SQLTxExec) => {
                        if list.len() < 3 {
                            return Err(CodegenError::CompileError(
                                "SQLTxExec expects (SQLTxExec tx query [params...])".to_string(),
                            ));
                        }
                        let tx = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let q = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if tx.ty != ValType::Int || q.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "SQLTxExec expects (Int tx, Str query, ...)".to_string(),
                            ));
                        }
                        if list.len() == 3 {
                            Ok(LoweredExpr {
                                code: format!("llir_sql_tx_exec_params({}, {}, 0, NULL)", tx.code, q.code),
                                ty: ValType::Int,
                            })
                        } else {
                            let mut binds = Vec::new();
                            for item in &list[3..] {
                                let p = Self::lower_expr(item, ctx, depth + 1)?;
                                binds.push(Self::sql_bind_expr(&p)?);
                            }
                            Ok(LoweredExpr {
                                code: format!(
                                    "llir_sql_tx_exec_params({}, {}, {}, (LlirSqlBind[]){{ {} }})",
                                    tx.code,
                                    q.code,
                                    binds.len(),
                                    binds.join(", ")
                                ),
                                ty: ValType::Int,
                            })
                        }
                    }
                    Expr::Atom(Opcode::SQLTxQuery) => {
                        if list.len() < 3 {
                            return Err(CodegenError::CompileError(
                                "SQLTxQuery expects (SQLTxQuery tx query [params...])".to_string(),
                            ));
                        }
                        let tx = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let q = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if tx.ty != ValType::Int || q.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "SQLTxQuery expects (Int tx, Str query, ...)".to_string(),
                            ));
                        }
                        if list.len() == 3 {
                            Ok(LoweredExpr {
                                code: format!("llir_sql_tx_query_params({}, {}, 0, NULL)", tx.code, q.code),
                                ty: ValType::Str,
                            })
                        } else {
                            let mut binds = Vec::new();
                            for item in &list[3..] {
                                let p = Self::lower_expr(item, ctx, depth + 1)?;
                                binds.push(Self::sql_bind_expr(&p)?);
                            }
                            Ok(LoweredExpr {
                                code: format!(
                                    "llir_sql_tx_query_params({}, {}, {}, (LlirSqlBind[]){{ {} }})",
                                    tx.code,
                                    q.code,
                                    binds.len(),
                                    binds.join(", ")
                                ),
                                ty: ValType::Str,
                            })
                        }
                    }
                    Expr::Atom(Opcode::SQLTxCommit) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "SQLTxCommit expects (SQLTxCommit tx)".to_string(),
                            ));
                        }
                        let tx = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if tx.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "SQLTxCommit tx handle must be Int".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_sql_tx_commit({})", tx.code),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::SQLTxRollback) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "SQLTxRollback expects (SQLTxRollback tx)".to_string(),
                            ));
                        }
                        let tx = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if tx.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "SQLTxRollback tx handle must be Int".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_sql_tx_rollback({})", tx.code),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::ReqMethod) => {
                        if list.len() != 1 {
                            return Err(CodegenError::CompileError(
                                "ReqMethod takes no arguments".to_string(),
                            ));
                        }
                        let req_arg = if ctx.has_curr_req {
                            "llir_curr_req"
                        } else {
                            "NULL"
                        };
                        Ok(LoweredExpr {
                            code: format!("llir_req_method_safe({})", req_arg),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::ReqPath) => {
                        if list.len() != 1 {
                            return Err(CodegenError::CompileError(
                                "ReqPath takes no arguments".to_string(),
                            ));
                        }
                        let req_arg = if ctx.has_curr_req {
                            "llir_curr_req"
                        } else {
                            "NULL"
                        };
                        Ok(LoweredExpr {
                            code: format!("llir_req_path_safe({})", req_arg),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::ReqBody) => {
                        if list.len() != 1 {
                            return Err(CodegenError::CompileError(
                                "ReqBody takes no arguments".to_string(),
                            ));
                        }
                        let req_arg = if ctx.has_curr_req {
                            "llir_curr_req"
                        } else {
                            "NULL"
                        };
                        Ok(LoweredExpr {
                            code: format!("llir_req_body_safe({})", req_arg),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::ReqQuery) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "ReqQuery expects (ReqQuery key)".to_string(),
                            ));
                        }
                        let k = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if k.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "ReqQuery key must be Str".to_string(),
                            ));
                        }
                        let req_arg = if ctx.has_curr_req {
                            "llir_curr_req"
                        } else {
                            "NULL"
                        };
                        Ok(LoweredExpr {
                            code: format!("llir_req_query({}, {})", req_arg, k.code),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::ReqHeader) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "ReqHeader expects (ReqHeader name)".to_string(),
                            ));
                        }
                        let k = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if k.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "ReqHeader name must be Str".to_string(),
                            ));
                        }
                        let req_arg = if ctx.has_curr_req {
                            "llir_curr_req"
                        } else {
                            "NULL"
                        };
                        Ok(LoweredExpr {
                            code: format!("llir_req_header({}, {})", req_arg, k.code),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::Param) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "Param expects (Param name)".to_string(),
                            ));
                        }
                        let k = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if k.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "Param name must be Str".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_route_param({})", k.code),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::Env) => {
                        if list.len() != 2 && list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "Env expects (Env name [default])".to_string(),
                            ));
                        }
                        let n = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if n.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "Env name must be Str".to_string(),
                            ));
                        }
                        let d = if list.len() == 3 {
                            let def = Self::lower_expr(&list[2], ctx, depth + 1)?;
                            if def.ty != ValType::Str {
                                return Err(CodegenError::CompileError(
                                    "Env fallback must be Str".to_string(),
                                ));
                            }
                            def.code
                        } else {
                            "\"\"".to_string()
                        };
                        Ok(LoweredExpr {
                            code: format!("llir_env_get({}, {})", n.code, d),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::Sh) => {
                        if list.len() < 2 {
                            return Err(CodegenError::CompileError(
                                "Sh expects (Sh cmd [args...])".to_string(),
                            ));
                        }
                        if list.len() == 2 {
                            let c = Self::lower_expr(&list[1], ctx, depth + 1)?;
                            if c.ty != ValType::Str {
                                return Err(CodegenError::CompileError(
                                    "Sh cmd must be Str".to_string(),
                                ));
                            }
                            Ok(LoweredExpr {
                                code: format!("llir_sh_exec_line({})", c.code),
                                ty: ValType::Str,
                            })
                        } else {
                            let mut args = Vec::new();
                            for item in &list[1..] {
                                let a = Self::lower_expr(item, ctx, depth + 1)?;
                                args.push(expr_to_str_code(&a)?);
                            }
                            let n = args.len();
                            args.push("NULL".to_string());
                            Ok(LoweredExpr {
                                code: format!(
                                    "llir_sh_exec_argv({}, (const char* const[]){{ {} }})",
                                    n,
                                    args.join(", ")
                                ),
                                ty: ValType::Str,
                            })
                        }
                    }
                    Expr::Atom(Opcode::Epoch) => {
                        if list.len() != 1 {
                            return Err(CodegenError::CompileError(
                                "Epoch takes no arguments".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: "llir_time_epoch()".to_string(),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::TParse) => {
                        if list.len() != 2 && list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "TParse expects (TParse str [fmt])".to_string(),
                            ));
                        }
                        let s = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if s.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "TParse input must be Str".to_string(),
                            ));
                        }
                        let f = if list.len() == 3 {
                            let fe = Self::lower_expr(&list[2], ctx, depth + 1)?;
                            if fe.ty != ValType::Str {
                                return Err(CodegenError::CompileError(
                                    "TParse fmt must be Str".to_string(),
                                ));
                            }
                            fe.code
                        } else {
                            "\"\"".to_string()
                        };
                        Ok(LoweredExpr {
                            code: format!("llir_time_parse({}, {})", s.code, f),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::TFmt) => {
                        if list.len() < 2 || list.len() > 4 {
                            return Err(CodegenError::CompileError(
                                "TFmt expects (TFmt epoch [fmt [tz]])".to_string(),
                            ));
                        }
                        let ep = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if ep.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "TFmt epoch must be Int".to_string(),
                            ));
                        }
                        let f = if list.len() >= 3 {
                            let fe = Self::lower_expr(&list[2], ctx, depth + 1)?;
                            if fe.ty != ValType::Str {
                                return Err(CodegenError::CompileError(
                                    "TFmt fmt must be Str".to_string(),
                                ));
                            }
                            fe.code
                        } else {
                            "\"\"".to_string()
                        };
                        let tz = if list.len() == 4 {
                            let te = Self::lower_expr(&list[3], ctx, depth + 1)?;
                            if te.ty == ValType::Int {
                                format!("llir_int_to_str({})", te.code)
                            } else if te.ty == ValType::Str {
                                te.code
                            } else {
                                return Err(CodegenError::CompileError(
                                    "TFmt tz must be Str or Int offset minutes".to_string(),
                                ));
                            }
                        } else {
                            "\"\"".to_string()
                        };
                        Ok(LoweredExpr {
                            code: format!("llir_time_fmt({}, {}, {})", ep.code, f, tz),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::Ok) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "Ok expects one value".to_string(),
                            ));
                        }
                        let value = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if value.ty == ValType::Void || matches!(value.ty, ValType::Struct(_)) {
                            return Err(CodegenError::CompileError(
                                "Ok cannot wrap Void or typed Struct values".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_result_ok({})", expr_to_val_code(&value)?),
                            ty: ValType::Result,
                        })
                    }
                    Expr::Atom(Opcode::Fail) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "Fail expects one message".to_string(),
                            ));
                        }
                        let message = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        Ok(LoweredExpr {
                            code: format!("llir_result_fail({})", expr_to_str_code(&message)?),
                            ty: ValType::Result,
                        })
                    }
                    Expr::Atom(Opcode::IsOk | Opcode::ResultValue | Opcode::ResultError) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "Result inspection expects one Result".to_string(),
                            ));
                        }
                        let result = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if !matches!(result.ty, ValType::Result | ValType::Dyn) {
                            return Err(CodegenError::CompileError(
                                "Result inspection requires Result or Dyn".to_string(),
                            ));
                        }
                        let (code, ty) = match &list[0] {
                            Expr::Atom(Opcode::IsOk) => {
                                (format!("llir_result_is_ok({})", result.code), ValType::Int)
                            }
                            Expr::Atom(Opcode::ResultValue) => {
                                (format!("llir_result_value({})", result.code), ValType::Dyn)
                            }
                            _ => (format!("llir_result_error({})", result.code), ValType::Str),
                        };
                        Ok(LoweredExpr { code, ty })
                    }
                    Expr::Atom(Opcode::Try) => Err(CodegenError::CompileError(
                        "Try expression must be used as a statement, (Set var (Try expr)), or (Ret (Try expr))"
                            .to_string(),
                    )),
                    Expr::Atom(Opcode::UnwrapOr) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "UnwrapOr expects (UnwrapOr result fallback)".to_string(),
                            ));
                        }
                        let result = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if !matches!(result.ty, ValType::Result | ValType::Dyn) {
                            return Err(CodegenError::CompileError(
                                "UnwrapOr requires Result or Dyn as first operand".to_string(),
                            ));
                        }
                        let fallback = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if fallback.ty == ValType::Void || matches!(fallback.ty, ValType::Struct(_))
                        {
                            return Err(CodegenError::CompileError(
                                "UnwrapOr fallback cannot be Void or typed Struct".to_string(),
                            ));
                        }
                        let raw_call = format!(
                            "llir_result_unwrap_or({}, {})",
                            result.code,
                            expr_to_val_code(&fallback)?
                        );
                        let code = match fallback.ty {
                            ValType::Int => format!("llir_val_to_int({})", raw_call),
                            ValType::Flt => format!("llir_val_to_flt({})", raw_call),
                            ValType::Str => format!("llir_val_to_str({})", raw_call),
                            _ => raw_call,
                        };
                        Ok(LoweredExpr {
                            code,
                            ty: fallback.ty,
                        })
                    }
                    Expr::Atom(Opcode::Shared) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "Shared expects (Shared value)".to_string(),
                            ));
                        }
                        let v = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if v.ty == ValType::Void || matches!(v.ty, ValType::Struct(_)) {
                            return Err(CodegenError::CompileError(
                                "Shared cannot wrap Void or typed Struct values".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_shared_new({})", expr_to_val_code(&v)?),
                            ty: ValType::Dyn,
                        })
                    }
                    Expr::Atom(op @ (Opcode::Share | Opcode::Weak | Opcode::Upgrade | Opcode::SharedGet | Opcode::Drop)) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "Shared/Weak handle op expects 1 argument".to_string(),
                            ));
                        }
                        let h = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if !matches!(h.ty, ValType::Dyn | ValType::Result) {
                            return Err(CodegenError::CompileError(
                                "Shared/Weak handle op requires Dyn handle".to_string(),
                            ));
                        }
                        let (code, ty) = match op {
                            Opcode::Share => (format!("llir_shared_clone({})", h.code), ValType::Dyn),
                            Opcode::Weak => (format!("llir_shared_weak({})", h.code), ValType::Dyn),
                            Opcode::Upgrade => (format!("llir_shared_upgrade({})", h.code), ValType::Result),
                            Opcode::SharedGet => (format!("llir_shared_get({})", h.code), ValType::Dyn),
                            _ => (format!("llir_shared_drop({})", h.code), ValType::Int),
                        };
                        Ok(LoweredExpr { code, ty })
                    }
                    Expr::Atom(Opcode::MutexNew) => {
                        if list.len() != 1 {
                            return Err(CodegenError::CompileError(
                                "MutexNew takes no arguments".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: "llir_mutex_new()".to_string(),
                            ty: ValType::Dyn,
                        })
                    }
                    Expr::Atom(
                        op @ (Opcode::MutexLock
                        | Opcode::MutexUnlock
                        | Opcode::MutexDrop
                        | Opcode::ChanRecv
                        | Opcode::ChanClose
                        | Opcode::ChanDrop),
                    ) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "Sync/Channel op expects 1 handle argument".to_string(),
                            ));
                        }
                        let h = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if !matches!(h.ty, ValType::Dyn | ValType::Result) {
                            return Err(CodegenError::CompileError(
                                "Sync/Channel op requires Dyn handle".to_string(),
                            ));
                        }
                        let (code, ty) = match op {
                            Opcode::MutexLock => {
                                (format!("llir_mutex_lock({})", h.code), ValType::Int)
                            }
                            Opcode::MutexUnlock => {
                                (format!("llir_mutex_unlock({})", h.code), ValType::Int)
                            }
                            Opcode::MutexDrop => {
                                (format!("llir_mutex_drop({})", h.code), ValType::Int)
                            }
                            Opcode::ChanRecv => {
                                (format!("llir_chan_recv({})", h.code), ValType::Result)
                            }
                            Opcode::ChanClose => {
                                (format!("llir_chan_close({})", h.code), ValType::Int)
                            }
                            _ => (format!("llir_chan_drop({})", h.code), ValType::Int),
                        };
                        Ok(LoweredExpr { code, ty })
                    }
                    Expr::Atom(Opcode::ChanNew) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "ChanNew expects (ChanNew capacity)".to_string(),
                            ));
                        }
                        let cap = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if cap.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "ChanNew capacity must be Int".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_chan_new({})", cap.code),
                            ty: ValType::Dyn,
                        })
                    }
                    Expr::Atom(Opcode::ChanSend) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "ChanSend expects (ChanSend ch value)".to_string(),
                            ));
                        }
                        let ch = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if !matches!(ch.ty, ValType::Dyn | ValType::Result) {
                            return Err(CodegenError::CompileError(
                                "ChanSend requires Dyn channel handle".to_string(),
                            ));
                        }
                        let val = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if val.ty == ValType::Void || matches!(val.ty, ValType::Struct(_)) {
                            return Err(CodegenError::CompileError(
                                "ChanSend cannot send Void or typed Struct values".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_chan_send({}, {})", ch.code, expr_to_val_code(&val)?),
                            ty: ValType::Result,
                        })
                    }
                    Expr::Atom(
                        op @ (Opcode::FFIOpen
                        | Opcode::FFISym
                        | Opcode::FFICall0
                        | Opcode::FFICall1
                        | Opcode::FFICall2
                        | Opcode::FFIClose),
                    ) => Self::lower_ffi_op(op, list, ctx, depth),
                    Expr::Atom(
                        op @ (Opcode::SdlOpen
                        | Opcode::SdlPollQuit
                        | Opcode::SdlClear
                        | Opcode::SdlRect
                        | Opcode::SdlPresent
                        | Opcode::SdlClose
                        | Opcode::SdlText
                        | Opcode::SdlSetVsync
                        | Opcode::SdlMouseX
                        | Opcode::SdlMouseY
                        | Opcode::SdlMouseDown
                        | Opcode::SdlWheel
                        | Opcode::SdlEdit
                        | Opcode::SdlKeyDown),
                    ) => Self::lower_sdl_op(op, list, ctx, depth),
                    Expr::Atom(Opcode::Result) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "Result expects one expression".to_string(),
                            ));
                        }
                        let value = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if value.ty == ValType::Void {
                            return Err(CodegenError::CompileError(
                                "Result cannot capture a Void expression".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!(
                                "(llir_err_clr(), llir_result_capture({}))",
                                expr_to_val_code(&value)?
                            ),
                            ty: ValType::Result,
                        })
                    }
                    Expr::Atom(Opcode::Err) => {
                        if list.len() != 1 {
                            return Err(CodegenError::CompileError(
                                "Err takes no arguments".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: "llir_err_get()".to_string(),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::UUID) => {
                        if list.len() != 1 {
                            return Err(CodegenError::CompileError(
                                "UUID takes no arguments".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: "llir_uuid_v4()".to_string(),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::UIGet) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "UIGet expects (UIGet widget)".to_string(),
                            ));
                        }
                        let w = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if w.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "UIGet requires Int widget handle".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_ui_get_text({})", w.code),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::UIChecked) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "UIChecked expects (UIChecked widget)".to_string(),
                            ));
                        }
                        let w = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if w.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "UIChecked requires Int widget handle".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_ui_checked({})", w.code),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::FileExists) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "FE expects (FE path)".to_string(),
                            ));
                        }
                        let p = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if p.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "FE path must be Str".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_file_exists({})", p.code),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::FSumInts) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "FSumInts expects (FSumInts path)".to_string(),
                            ));
                        }
                        let p = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if p.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "FSumInts path must be Str".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_file_sum_ints({})", p.code),
                            ty: ValType::Result,
                        })
                    }
                    Expr::Atom(Opcode::Variant) => Self::lower_variant_expr(list, ctx, depth),
                    Expr::Atom(Opcode::Mkdir) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "Mkdir expects (Mkdir path)".to_string(),
                            ));
                        }
                        let p = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if p.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "Mkdir path must be Str".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_mkdir({})", p.code),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::DirList) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "Dir expects (Dir path)".to_string(),
                            ));
                        }
                        let p = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if p.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "Dir path must be Str".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_dir_list({})", p.code),
                            ty: ValType::DynVec,
                        })
                    }
                    Expr::Atom(Opcode::B64Enc) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "B64Enc expects (B64Enc text)".to_string(),
                            ));
                        }
                        let text = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let text_code = expr_to_str_code(&text)?;
                        Ok(LoweredExpr {
                            code: format!("llir_base64_encode({})", text_code),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::B64Dec) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "B64Dec expects (B64Dec base64)".to_string(),
                            ));
                        }
                        let encoded = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let encoded_code = expr_to_str_code(&encoded)?;
                        Ok(LoweredExpr {
                            code: format!("llir_base64_decode({})", encoded_code),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::SHA256) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "SHA256 expects (SHA256 data)".to_string(),
                            ));
                        }
                        let d = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let dc = expr_to_str_code(&d)?;
                        Ok(LoweredExpr {
                            code: format!("llir_sha256_hex({})", dc),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::HMAC) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "HMAC expects (HMAC key data)".to_string(),
                            ));
                        }
                        let k = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let d = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        let kc = expr_to_str_code(&k)?;
                        let dc = expr_to_str_code(&d)?;
                        Ok(LoweredExpr {
                            code: format!("llir_hmac_sha256_hex({}, {})", kc, dc),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::WSConnect) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "WSConnect expects (WSConnect url)".to_string(),
                            ));
                        }
                        let u = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if u.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "WSConnect url must be Str".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_ws_connect({})", u.code),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::WSSend) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "WSSend expects (WSSend ws msg)".to_string(),
                            ));
                        }
                        let ws = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let msg = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if ws.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "WSSend handle must be Int".to_string(),
                            ));
                        }
                        let mc = expr_to_str_code(&msg)?;
                        Ok(LoweredExpr {
                            code: format!("llir_ws_send({}, {})", ws.code, mc),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::WSRecv) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "WSRecv expects (WSRecv ws)".to_string(),
                            ));
                        }
                        let ws = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if ws.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "WSRecv handle must be Int".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_ws_recv({})", ws.code),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::WSPoll) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "WSPoll expects (WSPoll ws timeout_ms)".to_string(),
                            ));
                        }
                        let ws = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let timeout = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if ws.ty != ValType::Int || timeout.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "WSPoll handle and timeout_ms must be Int".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_ws_poll({}, {})", ws.code, timeout.code),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::WSEof) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "WSEof expects (WSEof ws)".to_string(),
                            ));
                        }
                        let ws = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if ws.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "WSEof handle must be Int".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_ws_eof({})", ws.code),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::WSCloseCode) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "WSCloseCode expects (WSCloseCode ws)".to_string(),
                            ));
                        }
                        let ws = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if ws.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "WSCloseCode handle must be Int".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!("llir_ws_close_code({})", ws.code),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::RxMatch) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "RxMatch expects (RxMatch pat str)".to_string(),
                            ));
                        }
                        let pat = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let s = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if pat.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "RxMatch pattern must be Str".to_string(),
                            ));
                        }
                        let sc = expr_to_str_code(&s)?;
                        Ok(LoweredExpr {
                            code: format!("llir_rx_match({}, {})", pat.code, sc),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::RxFind) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "RxFind expects (RxFind pat str)".to_string(),
                            ));
                        }
                        let pat = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let s = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        if pat.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "RxFind pattern must be Str".to_string(),
                            ));
                        }
                        let sc = expr_to_str_code(&s)?;
                        Ok(LoweredExpr {
                            code: format!("llir_rx_find({}, {})", pat.code, sc),
                            ty: ValType::DynVec,
                        })
                    }
                    Expr::Atom(Opcode::RxRep) => {
                        if list.len() != 4 {
                            return Err(CodegenError::CompileError(
                                "RxRep expects (RxRep pat str repl)".to_string(),
                            ));
                        }
                        let pat = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let s = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        let rep = Self::lower_expr(&list[3], ctx, depth + 1)?;
                        if pat.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "RxRep pattern must be Str".to_string(),
                            ));
                        }
                        let sc = expr_to_str_code(&s)?;
                        let rc = expr_to_str_code(&rep)?;
                        Ok(LoweredExpr {
                            code: format!("llir_rx_rep({}, {}, {})", pat.code, sc, rc),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::CSVDec) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "CSVDec expects (CSVDec csv_str)".to_string(),
                            ));
                        }
                        let s = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let sc = expr_to_str_code(&s)?;
                        Ok(LoweredExpr {
                            code: format!("llir_csv_decode({})", sc),
                            ty: ValType::DynVec,
                        })
                    }
                    Expr::Atom(Opcode::CSVEnc) => {
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "CSVEnc expects (CSVEnc rows)".to_string(),
                            ));
                        }
                        let v = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let vc = match v.ty {
                            ValType::DynVec => v.code,
                            ValType::Dyn => format!("(({}).v)", v.code),
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "CSVEnc requires Vec/Dyn".to_string(),
                                ))
                            }
                        };
                        Ok(LoweredExpr {
                            code: format!("llir_csv_encode({})", vc),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::GPUAvailable) => {
                        if list.len() != 1 {
                            return Err(CodegenError::CompileError(
                                "GPUAvailable takes no arguments".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: "llir_gpu_available()".to_string(),
                            ty: ValType::Int,
                        })
                    }
                    Expr::Atom(Opcode::GPUInfo) => {
                        if list.len() != 1 {
                            return Err(CodegenError::CompileError(
                                "GPUInfo takes no arguments".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: "llir_gpu_info()".to_string(),
                            ty: ValType::Str,
                        })
                    }
                    Expr::Atom(Opcode::GPUAdd | Opcode::GPUMul | Opcode::GPUDot) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "GPU vec op expects (op vec_a vec_b)".to_string(),
                            ));
                        }
                        let a = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let b = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        let ac = match a.ty {
                            ValType::DynVec => a.code,
                            ValType::Dyn => format!("(({}).v)", a.code),
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "GPU operand must be Vec/Dyn".to_string(),
                                ))
                            }
                        };
                        let bc = match b.ty {
                            ValType::DynVec => b.code,
                            ValType::Dyn => format!("(({}).v)", b.code),
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "GPU operand must be Vec/Dyn".to_string(),
                                ))
                            }
                        };
                        match &list[0] {
                            Expr::Atom(Opcode::GPUAdd) => Ok(LoweredExpr {
                                code: format!("llir_gpu_vec_op({}, {}, 0)", ac, bc),
                                ty: ValType::DynVec,
                            }),
                            Expr::Atom(Opcode::GPUMul) => Ok(LoweredExpr {
                                code: format!("llir_gpu_vec_op({}, {}, 1)", ac, bc),
                                ty: ValType::DynVec,
                            }),
                            _ => Ok(LoweredExpr {
                                code: format!("llir_gpu_dot({}, {})", ac, bc),
                                ty: ValType::Flt,
                            }),
                        }
                    }
                    Expr::Atom(Opcode::GPUMatMul) => {
                        if list.len() != 6 {
                            return Err(CodegenError::CompileError(
                                "GPUMatMul expects (GPUMatMul a b m k n)".to_string(),
                            ));
                        }
                        let a = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let b = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        let m = Self::lower_expr(&list[3], ctx, depth + 1)?;
                        let k = Self::lower_expr(&list[4], ctx, depth + 1)?;
                        let n = Self::lower_expr(&list[5], ctx, depth + 1)?;
                        let ac = match a.ty {
                            ValType::DynVec => a.code,
                            ValType::Dyn => format!("(({}).v)", a.code),
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "GPUMatMul operand must be Vec/Dyn".to_string(),
                                ))
                            }
                        };
                        let bc = match b.ty {
                            ValType::DynVec => b.code,
                            ValType::Dyn => format!("(({}).v)", b.code),
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "GPUMatMul operand must be Vec/Dyn".to_string(),
                                ))
                            }
                        };
                        if m.ty != ValType::Int || k.ty != ValType::Int || n.ty != ValType::Int {
                            return Err(CodegenError::CompileError(
                                "GPUMatMul dims must be Int".to_string(),
                            ));
                        }
                        Ok(LoweredExpr {
                            code: format!(
                                "llir_gpu_matmul({}, {}, {}, {}, {})",
                                ac, bc, m.code, k.code, n.code
                            ),
                            ty: ValType::DynVec,
                        })
                    }
                    Expr::Atom(Opcode::GPUKernel) => {
                        if list.len() != 4 && list.len() != 5 {
                            return Err(CodegenError::CompileError(
                                "GPUKernel expects (GPUKernel cl_src fn_name vec_a [vec_b])"
                                    .to_string(),
                            ));
                        }
                        let src = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        let fnm = Self::lower_expr(&list[2], ctx, depth + 1)?;
                        let a = Self::lower_expr(&list[3], ctx, depth + 1)?;
                        if src.ty != ValType::Str || fnm.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "GPUKernel source & name must be Str".to_string(),
                            ));
                        }
                        let ac = match a.ty {
                            ValType::DynVec => a.code,
                            ValType::Dyn => format!("(({}).v)", a.code),
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "GPUKernel operand must be Vec/Dyn".to_string(),
                                ))
                            }
                        };
                        let bc = if list.len() == 5 {
                            let b = Self::lower_expr(&list[4], ctx, depth + 1)?;
                            match b.ty {
                                ValType::DynVec => b.code,
                                ValType::Dyn => format!("(({}).v)", b.code),
                                _ => {
                                    return Err(CodegenError::CompileError(
                                        "GPUKernel second vec must be Vec/Dyn".to_string(),
                                    ))
                                }
                            }
                        } else {
                            "NULL".to_string()
                        };
                        Ok(LoweredExpr {
                            code: format!(
                                "llir_gpu_kernel({}, {}, {}, {})",
                                src.code, fnm.code, ac, bc
                            ),
                            ty: ValType::DynVec,
                        })
                    }
                    other => Err(CodegenError::CompileError(format!(
                        "Unsupported or non-value expression {:?}",
                        other
                    ))),
                }
            }
            _ => Err(CodegenError::CompileError(
                "Invalid expression atom".to_string(),
            )),
        }
    }

    pub(super) fn lower_file_read(
        list: &[Expr],
        ctx: &LoweringCtx,
        depth: usize,
        owned: bool,
    ) -> Result<String, CodegenError> {
        let kv = matches!(list.first(), Some(Expr::Atom(Opcode::KVGet)));
        let (opcode, operand, runtime) = match (kv, owned) {
            (true, true) => ("KVGet", "key", "llir_kv_get_owned"),
            (true, false) => ("KVGet", "key", "llir_kv_get"),
            (false, true) => ("FR", "path", "llir_read_file_owned"),
            (false, false) => ("FR", "path", "llir_read_file_str"),
        };
        if list.len() != 2 {
            return Err(CodegenError::CompileError(format!(
                "{opcode} expects ({opcode} {operand})"
            )));
        }
        if kv {
            if let Expr::Atom(Opcode::ConstStr(key)) = &list[1] {
                validate_kv_literal(key)?;
            }
        }
        let arg = Self::lower_expr(&list[1], ctx, depth + 1)?;
        if arg.ty != ValType::Str {
            return Err(CodegenError::CompileError(format!(
                "{opcode} requires a Str {operand}"
            )));
        }
        Ok(format!("{runtime}({})", arg.code))
    }

    pub(super) fn sql_bind_expr(p: &LoweredExpr) -> Result<String, CodegenError> {
        match p.ty {
            ValType::Int => Ok(format!("llir_sql_bind_int((int64_t)({}))", p.code)),
            ValType::Flt => Ok(format!("llir_sql_bind_flt({})", p.code)),
            ValType::Str => Ok(format!("llir_sql_bind_str({})", p.code)),
            ValType::Dyn => Ok(format!("llir_sql_bind_val({})", p.code)),
            _ => Err(CodegenError::CompileError(format!(
                "SQL bind param must be Int, Flt, Str, or Dyn (got {:?})",
                p.ty
            ))),
        }
    }
}
