use super::{expr_to_val_code, CodegenError, Compiler, LoweredExpr, LoweringCtx, ValType};
use llir_syntax::ast::{Expr, Opcode};

impl Compiler {
    pub(super) fn lower_ffi_op(
        op: &Opcode,
        list: &[Expr],
        ctx: &LoweringCtx,
        depth: usize,
    ) -> Result<LoweredExpr, CodegenError> {
        let lower_handle = |idx: usize, err_msg: &str| -> Result<LoweredExpr, CodegenError> {
            let h = Self::lower_expr(&list[idx], ctx, depth + 1)?;
            if !matches!(h.ty, ValType::Dyn | ValType::Result) {
                return Err(CodegenError::CompileError(err_msg.to_string()));
            }
            Ok(h)
        };
        let lower_ffi_arg = |idx: usize, op_name: &str| -> Result<String, CodegenError> {
            let arg = Self::lower_expr(&list[idx], ctx, depth + 1)?;
            if arg.ty == ValType::Void || matches!(arg.ty, ValType::Struct(_)) {
                return Err(CodegenError::CompileError(format!(
                    "{} argument cannot be Void or typed Struct",
                    op_name
                )));
            }
            expr_to_val_code(&arg)
        };

        match op {
            Opcode::FFIOpen => {
                if list.len() != 2 {
                    return Err(CodegenError::CompileError(
                        "FFIOpen expects (FFIOpen path)".to_string(),
                    ));
                }
                let path = Self::lower_expr(&list[1], ctx, depth + 1)?;
                if path.ty != ValType::Str {
                    return Err(CodegenError::CompileError(
                        "FFIOpen path must be Str".to_string(),
                    ));
                }
                Ok(LoweredExpr {
                    code: format!("llir_ffi_open({})", path.code),
                    ty: ValType::Result,
                })
            }
            Opcode::FFISym => {
                if list.len() != 3 {
                    return Err(CodegenError::CompileError(
                        "FFISym expects (FFISym lib name)".to_string(),
                    ));
                }
                let lib = lower_handle(1, "FFISym requires Dyn library handle")?;
                let name = Self::lower_expr(&list[2], ctx, depth + 1)?;
                if name.ty != ValType::Str {
                    return Err(CodegenError::CompileError(
                        "FFISym symbol name must be Str".to_string(),
                    ));
                }
                Ok(LoweredExpr {
                    code: format!("llir_ffi_sym({}, {})", lib.code, name.code),
                    ty: ValType::Result,
                })
            }
            Opcode::FFICall0 => {
                if list.len() != 2 {
                    return Err(CodegenError::CompileError(
                        "FFICall0 expects (FFICall0 fn_handle)".to_string(),
                    ));
                }
                let f = lower_handle(1, "FFICall0 requires Dyn symbol handle")?;
                Ok(LoweredExpr {
                    code: format!("llir_ffi_call0({})", f.code),
                    ty: ValType::Result,
                })
            }
            Opcode::FFICall1 => {
                if list.len() != 3 {
                    return Err(CodegenError::CompileError(
                        "FFICall1 expects (FFICall1 fn_handle arg1)".to_string(),
                    ));
                }
                let f = lower_handle(1, "FFICall1 requires Dyn symbol handle")?;
                let a1 = lower_ffi_arg(2, "FFICall1")?;
                Ok(LoweredExpr {
                    code: format!("llir_ffi_call1({}, {})", f.code, a1),
                    ty: ValType::Result,
                })
            }
            Opcode::FFICall2 => {
                if list.len() != 4 {
                    return Err(CodegenError::CompileError(
                        "FFICall2 expects (FFICall2 fn_handle arg1 arg2)".to_string(),
                    ));
                }
                let f = lower_handle(1, "FFICall2 requires Dyn symbol handle")?;
                let a1 = lower_ffi_arg(2, "FFICall2")?;
                let a2 = lower_ffi_arg(3, "FFICall2")?;
                Ok(LoweredExpr {
                    code: format!("llir_ffi_call2({}, {}, {})", f.code, a1, a2),
                    ty: ValType::Result,
                })
            }
            Opcode::FFIClose => {
                if list.len() != 2 {
                    return Err(CodegenError::CompileError(
                        "FFIClose expects (FFIClose lib)".to_string(),
                    ));
                }
                let lib = lower_handle(1, "FFIClose requires Dyn library handle")?;
                Ok(LoweredExpr {
                    code: format!("llir_ffi_close({})", lib.code),
                    ty: ValType::Int,
                })
            }
            _ => unreachable!("non-FFI opcode passed to lower_ffi_op"),
        }
    }

    pub(super) fn lower_sdl_op(
        op: &Opcode,
        list: &[Expr],
        ctx: &LoweringCtx,
        depth: usize,
    ) -> Result<LoweredExpr, CodegenError> {
        let lower_win = |idx: usize| -> Result<LoweredExpr, CodegenError> {
            let h = Self::lower_expr(&list[idx], ctx, depth + 1)?;
            if !matches!(h.ty, ValType::Dyn | ValType::Result) {
                return Err(CodegenError::CompileError(
                    "SDL op requires Dyn window handle".to_string(),
                ));
            }
            Ok(h)
        };
        let lower_int = |idx: usize, label: &str| -> Result<String, CodegenError> {
            let v = Self::lower_expr(&list[idx], ctx, depth + 1)?;
            if v.ty != ValType::Int {
                return Err(CodegenError::CompileError(format!("{} must be Int", label)));
            }
            Ok(v.code)
        };

        match op {
            Opcode::SdlOpen => {
                if list.len() != 4 {
                    return Err(CodegenError::CompileError(
                        "SdlOpen expects (SdlOpen title width height)".to_string(),
                    ));
                }
                let title = Self::lower_expr(&list[1], ctx, depth + 1)?;
                if title.ty != ValType::Str {
                    return Err(CodegenError::CompileError(
                        "SdlOpen title must be Str".to_string(),
                    ));
                }
                let w = lower_int(2, "SdlOpen width")?;
                let h = lower_int(3, "SdlOpen height")?;
                Ok(LoweredExpr {
                    code: format!("llir_sdl_open({}, {}, {})", title.code, w, h),
                    ty: ValType::Result,
                })
            }
            Opcode::SdlPollQuit => {
                if list.len() != 2 {
                    return Err(CodegenError::CompileError(
                        "SdlPollQuit expects (SdlPollQuit win)".to_string(),
                    ));
                }
                let win = lower_win(1)?;
                Ok(LoweredExpr {
                    code: format!("llir_sdl_poll_quit({})", win.code),
                    ty: ValType::Int,
                })
            }
            Opcode::SdlClear => {
                if list.len() != 5 {
                    return Err(CodegenError::CompileError(
                        "SdlClear expects (SdlClear win r g b)".to_string(),
                    ));
                }
                let win = lower_win(1)?;
                let r = lower_int(2, "SdlClear r")?;
                let g = lower_int(3, "SdlClear g")?;
                let b = lower_int(4, "SdlClear b")?;
                Ok(LoweredExpr {
                    code: format!("llir_sdl_clear({}, {}, {}, {})", win.code, r, g, b),
                    ty: ValType::Int,
                })
            }
            Opcode::SdlRect => {
                if list.len() != 9 {
                    return Err(CodegenError::CompileError(
                        "SdlRect expects (SdlRect win x y w h r g b)".to_string(),
                    ));
                }
                let win = lower_win(1)?;
                let x = lower_int(2, "SdlRect x")?;
                let y = lower_int(3, "SdlRect y")?;
                let w = lower_int(4, "SdlRect w")?;
                let h = lower_int(5, "SdlRect h")?;
                let r = lower_int(6, "SdlRect r")?;
                let g = lower_int(7, "SdlRect g")?;
                let b = lower_int(8, "SdlRect b")?;
                Ok(LoweredExpr {
                    code: format!(
                        "llir_sdl_rect({}, {}, {}, {}, {}, {}, {}, {})",
                        win.code, x, y, w, h, r, g, b
                    ),
                    ty: ValType::Int,
                })
            }
            Opcode::SdlPresent => {
                if list.len() != 2 {
                    return Err(CodegenError::CompileError(
                        "SdlPresent expects (SdlPresent win)".to_string(),
                    ));
                }
                let win = lower_win(1)?;
                Ok(LoweredExpr {
                    code: format!("llir_sdl_present({})", win.code),
                    ty: ValType::Int,
                })
            }
            Opcode::SdlClose => {
                if list.len() != 2 {
                    return Err(CodegenError::CompileError(
                        "SdlClose expects (SdlClose win)".to_string(),
                    ));
                }
                let win = lower_win(1)?;
                Ok(LoweredExpr {
                    code: format!("llir_sdl_close({})", win.code),
                    ty: ValType::Int,
                })
            }
            Opcode::SdlText => {
                if list.len() != 8 {
                    return Err(CodegenError::CompileError(
                        "SdlText expects (SdlText win text x y r g b)".to_string(),
                    ));
                }
                let win = lower_win(1)?;
                let text = Self::lower_expr(&list[2], ctx, depth + 1)?;
                if text.ty != ValType::Str {
                    return Err(CodegenError::CompileError(
                        "SdlText text must be Str".to_string(),
                    ));
                }
                let x = lower_int(3, "SdlText x")?;
                let y = lower_int(4, "SdlText y")?;
                let r = lower_int(5, "SdlText r")?;
                let g = lower_int(6, "SdlText g")?;
                let b = lower_int(7, "SdlText b")?;
                Ok(LoweredExpr {
                    code: format!(
                        "llir_sdl_text({}, {}, {}, {}, {}, {}, {})",
                        win.code, text.code, x, y, r, g, b
                    ),
                    ty: ValType::Int,
                })
            }
            Opcode::SdlSetVsync => {
                if list.len() != 3 {
                    return Err(CodegenError::CompileError(
                        "SdlSetVsync expects (SdlSetVsync win mode)".to_string(),
                    ));
                }
                let win = lower_win(1)?;
                let mode = lower_int(2, "SdlSetVsync mode")?;
                Ok(LoweredExpr {
                    code: format!("llir_sdl_set_vsync({}, {})", win.code, mode),
                    ty: ValType::Int,
                })
            }
            Opcode::SdlMouseX => {
                if list.len() != 2 {
                    return Err(CodegenError::CompileError(
                        "SdlMouseX expects (SdlMouseX win)".to_string(),
                    ));
                }
                let win = lower_win(1)?;
                Ok(LoweredExpr {
                    code: format!("llir_sdl_mouse_x({})", win.code),
                    ty: ValType::Int,
                })
            }
            Opcode::SdlMouseY => {
                if list.len() != 2 {
                    return Err(CodegenError::CompileError(
                        "SdlMouseY expects (SdlMouseY win)".to_string(),
                    ));
                }
                let win = lower_win(1)?;
                Ok(LoweredExpr {
                    code: format!("llir_sdl_mouse_y({})", win.code),
                    ty: ValType::Int,
                })
            }
            Opcode::SdlMouseDown => {
                if list.len() != 2 {
                    return Err(CodegenError::CompileError(
                        "SdlMouseDown expects (SdlMouseDown win)".to_string(),
                    ));
                }
                let win = lower_win(1)?;
                Ok(LoweredExpr {
                    code: format!("llir_sdl_mouse_down({})", win.code),
                    ty: ValType::Int,
                })
            }
            Opcode::SdlWheel => {
                if list.len() != 2 {
                    return Err(CodegenError::CompileError(
                        "SdlWheel expects (SdlWheel win)".to_string(),
                    ));
                }
                let win = lower_win(1)?;
                Ok(LoweredExpr {
                    code: format!("llir_sdl_wheel({})", win.code),
                    ty: ValType::Int,
                })
            }
            Opcode::SdlEdit => {
                if list.len() != 4 {
                    return Err(CodegenError::CompileError(
                        "SdlEdit expects (SdlEdit win value limit)".to_string(),
                    ));
                }
                let win = lower_win(1)?;
                let value = Self::lower_expr(&list[2], ctx, depth + 1)?;
                if value.ty != ValType::Str {
                    return Err(CodegenError::CompileError(
                        "SdlEdit value must be Str".to_string(),
                    ));
                }
                let limit = lower_int(3, "SdlEdit limit")?;
                Ok(LoweredExpr {
                    code: format!("llir_sdl_edit({}, {}, {})", win.code, value.code, limit),
                    ty: ValType::Str,
                })
            }
            Opcode::SdlKeyDown => {
                if list.len() != 3 {
                    return Err(CodegenError::CompileError(
                        "SdlKeyDown expects (SdlKeyDown win scancode)".to_string(),
                    ));
                }
                let win = lower_win(1)?;
                let sc = lower_int(2, "SdlKeyDown scancode")?;
                Ok(LoweredExpr {
                    code: format!("llir_sdl_key_down({}, {})", win.code, sc),
                    ty: ValType::Int,
                })
            }
            _ => unreachable!("non-SDL opcode passed to lower_sdl_op"),
        }
    }
}
