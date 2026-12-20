use super::{
    merge_val_types, validate_ident, CodegenError, Compiler, FnSig, StructInfo, ValType,
    MAX_CODEGEN_DEPTH,
};
use llir_syntax::ast::{Expr, Opcode};
use std::collections::HashMap;

impl Compiler {
    pub(super) fn infer_expr_type(
        expr: &Expr,
        fn_sigs: &HashMap<String, FnSig>,
        scope: &HashMap<String, ValType>,
        structs: &HashMap<String, StructInfo>,
        depth: usize,
    ) -> Result<ValType, CodegenError> {
        if depth > MAX_CODEGEN_DEPTH {
            return Err(CodegenError::CompileError(
                "Maximum nesting depth exceeded".to_string(),
            ));
        }
        match expr {
            Expr::Atom(Opcode::ConstI32(_)) => Ok(ValType::Int),
            Expr::Atom(Opcode::ConstF64(_)) => Ok(ValType::Flt),
            Expr::Atom(Opcode::ConstStr(_)) => Ok(ValType::Str),
            Expr::Ident(name) => {
                validate_ident(name)?;
                Ok(scope.get(name).copied().unwrap_or(ValType::Int))
            }
            Expr::List(list) => {
                if list.is_empty() {
                    return Err(CodegenError::CompileError(
                        "Empty expression list () is not valid".to_string(),
                    ));
                }
                match &list[0] {
                    Expr::Atom(
                        Opcode::Cat
                        | Opcode::Str
                        | Opcode::JGet
                        | Opcode::JEnc
                        | Opcode::KVGet
                        | Opcode::FileRead
                        | Opcode::Http
                        | Opcode::SQL
                        | Opcode::SQLTxQuery
                        | Opcode::ReqMethod
                        | Opcode::ReqPath
                        | Opcode::ReqBody
                        | Opcode::ReqQuery
                        | Opcode::ReqHeader
                        | Opcode::ReqId
                        | Opcode::HttpHeader
                        | Opcode::HttpRespHeader
                        | Opcode::ArgGet
                        | Opcode::Param
                        | Opcode::SubStr
                        | Opcode::Trim
                        | Opcode::Chr
                        | Opcode::SBStr
                        | Opcode::Lower
                        | Opcode::Upper
                        | Opcode::Rep
                        | Opcode::UrlEnc
                        | Opcode::UrlDec
                        | Opcode::Join
                        | Opcode::TFmt
                        | Opcode::UUID
                        | Opcode::B64Enc
                        | Opcode::B64Dec
                        | Opcode::Env
                        | Opcode::Sh
                        | Opcode::Err
                        | Opcode::UIGet
                        | Opcode::SHA256
                        | Opcode::HMAC
                        | Opcode::WSRecv
                        | Opcode::RxRep
                        | Opcode::CSVEnc
                        | Opcode::GPUInfo,
                    ) => Ok(ValType::Str),

                    Expr::Atom(Opcode::MGet) => {
                        if list.len() >= 2 {
                            let mty = Self::infer_expr_type(
                                &list[1],
                                fn_sigs,
                                scope,
                                structs,
                                depth + 1,
                            )?;
                            match mty {
                                ValType::DynMap | ValType::Dyn => Ok(ValType::Dyn),
                                _ => Ok(ValType::Str),
                            }
                        } else {
                            Ok(ValType::Str)
                        }
                    }

                    Expr::Atom(Opcode::JDec | Opcode::JPath) => Ok(ValType::Dyn),
                    Expr::Atom(Opcode::Ok | Opcode::Fail) => Ok(ValType::Result),
                    Expr::Atom(Opcode::IsOk) => Ok(ValType::Int),
                    Expr::Atom(Opcode::ResultValue) => Ok(ValType::Dyn),
                    Expr::Atom(Opcode::ResultError) => Ok(ValType::Str),
                    Expr::Atom(Opcode::Try) => Ok(ValType::Dyn),
                    Expr::Atom(
                        Opcode::Shared
                        | Opcode::Share
                        | Opcode::Weak
                        | Opcode::SharedGet
                        | Opcode::MutexNew
                        | Opcode::ChanNew,
                    ) => Ok(ValType::Dyn),
                    Expr::Atom(
                        Opcode::Upgrade
                        | Opcode::ChanSend
                        | Opcode::ChanRecv
                        | Opcode::FSumInts
                        | Opcode::FFIOpen
                        | Opcode::FFISym
                        | Opcode::FFICall0
                        | Opcode::FFICall1
                        | Opcode::FFICall2
                        | Opcode::SdlOpen,
                    ) => Ok(ValType::Result),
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
                        | Opcode::SdlSetVsync
                        | Opcode::SdlMouseX
                        | Opcode::SdlMouseY
                        | Opcode::SdlMouseDown
                        | Opcode::SdlWheel
                        | Opcode::SdlKeyDown,
                    ) => Ok(ValType::Int),
                    Expr::Atom(Opcode::SdlEdit) => Ok(ValType::Str),
                    Expr::Atom(Opcode::UnwrapOr) => {
                        if list.len() == 3 {
                            Self::infer_expr_type(&list[2], fn_sigs, scope, structs, depth + 1)
                        } else {
                            Ok(ValType::Dyn)
                        }
                    }
                    Expr::Atom(
                        Opcode::VecLit
                        | Opcode::Split
                        | Opcode::Words
                        | Opcode::MKeys
                        | Opcode::DirList
                        | Opcode::RxFind
                        | Opcode::CSVDec
                        | Opcode::GPUAdd
                        | Opcode::GPUMul
                        | Opcode::GPUMatMul
                        | Opcode::GPUKernel,
                    ) => Ok(ValType::DynVec),
                    Expr::Atom(Opcode::MapLit | Opcode::Variant) => Ok(ValType::DynMap),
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
                        let info = structs.get(name).ok_or_else(|| {
                            CodegenError::CompileError(format!("Unknown Struct '{}'", name))
                        })?;
                        if list.len() != info.fields.len() + 2 {
                            return Err(CodegenError::CompileError(format!(
                                "New {} expects {} fields",
                                name,
                                info.fields.len()
                            )));
                        }
                        for (arg, field) in list[2..].iter().zip(&info.fields) {
                            let got =
                                Self::infer_expr_type(arg, fn_sigs, scope, structs, depth + 1)?;
                            if got != field.ty && !(field.ty == ValType::Flt && got == ValType::Int)
                            {
                                return Err(CodegenError::CompileError(format!(
                                    "New {} field '{}' expects {:?}, got {:?}",
                                    name, field.name, field.ty, got
                                )));
                            }
                        }
                        Ok(ValType::Struct(info.id))
                    }
                    Expr::Atom(Opcode::Field) => {
                        if list.len() != 3 {
                            return Err(CodegenError::CompileError(
                                "Field expects (Field record name)".to_string(),
                            ));
                        }
                        let rty =
                            Self::infer_expr_type(&list[1], fn_sigs, scope, structs, depth + 1)?;
                        let (sid, field_name) = match (rty, &list[2]) {
                            (ValType::Struct(sid), Expr::Ident(name)) => (sid, name),
                            _ => {
                                return Err(CodegenError::CompileError(
                                    "Field requires a typed Struct and field identifier"
                                        .to_string(),
                                ))
                            }
                        };
                        structs
                            .values()
                            .find(|s| s.id == sid)
                            .and_then(|s| s.fields.iter().find(|f| f.name == *field_name))
                            .map(|f| f.ty)
                            .ok_or_else(|| {
                                CodegenError::CompileError(format!(
                                    "Unknown field '{}'",
                                    field_name
                                ))
                            })
                    }

                    Expr::Atom(Opcode::VGet) => {
                        if list.len() >= 2 {
                            let vty = Self::infer_expr_type(
                                &list[1],
                                fn_sigs,
                                scope,
                                structs,
                                depth + 1,
                            )?;
                            match vty {
                                ValType::DynVec | ValType::Dyn => Ok(ValType::Dyn),
                                _ => Ok(ValType::Int),
                            }
                        } else {
                            Ok(ValType::Int)
                        }
                    }

                    Expr::Atom(Opcode::FltCast | Opcode::GPUDot) => Ok(ValType::Flt),
                    Expr::Atom(Opcode::Round) => {
                        if list.len() == 3 {
                            Ok(ValType::Flt)
                        } else {
                            Ok(ValType::Int)
                        }
                    }

                    Expr::Atom(Opcode::Add | Opcode::Sub | Opcode::Mul | Opcode::Div) => {
                        let t1 = if list.len() > 1 {
                            Self::infer_expr_type(&list[1], fn_sigs, scope, structs, depth + 1)?
                        } else {
                            ValType::Int
                        };
                        let t2 = if list.len() > 2 {
                            Self::infer_expr_type(&list[2], fn_sigs, scope, structs, depth + 1)?
                        } else {
                            ValType::Int
                        };
                        if t1 == ValType::Flt || t2 == ValType::Flt {
                            Ok(ValType::Flt)
                        } else {
                            Ok(ValType::Int)
                        }
                    }

                    Expr::Atom(Opcode::If) if list.len() == 4 => {
                        let t1 =
                            Self::infer_expr_type(&list[2], fn_sigs, scope, structs, depth + 1)?;
                        let t2 =
                            Self::infer_expr_type(&list[3], fn_sigs, scope, structs, depth + 1)?;
                        Ok(merge_val_types(Some(t1), t2))
                    }

                    Expr::Atom(Opcode::Call) => {
                        if list.len() < 2 {
                            return Err(CodegenError::CompileError(
                                "Call requires a function name".to_string(),
                            ));
                        }
                        if let Expr::Ident(fname) = &list[1] {
                            validate_ident(fname)?;
                            if let Some(sig) = fn_sigs.get(fname) {
                                Ok(sig.ret_type)
                            } else {
                                Err(CodegenError::CompileError(format!(
                                    "Call to undefined function '{}'",
                                    fname
                                )))
                            }
                        } else {
                            Err(CodegenError::CompileError(
                                "Call target must be a function identifier".to_string(),
                            ))
                        }
                    }

                    Expr::Atom(
                        Opcode::Mod
                        | Opcode::Eq
                        | Opcode::Neq
                        | Opcode::Lt
                        | Opcode::Lte
                        | Opcode::Gt
                        | Opcode::Gte
                        | Opcode::And
                        | Opcode::Or
                        | Opcode::Not
                        | Opcode::Get
                        | Opcode::Len
                        | Opcode::EqS
                        | Opcode::EqSCT
                        | Opcode::Has
                        | Opcode::Starts
                        | Opcode::ByteAt
                        | Opcode::SBNew
                        | Opcode::SBPush
                        | Opcode::SBLen
                        | Opcode::SBFree
                        | Opcode::Ends
                        | Opcode::Idx
                        | Opcode::VLen
                        | Opcode::MHas
                        | Opcode::IntCast
                        | Opcode::Epoch
                        | Opcode::FileExists
                        | Opcode::Mkdir
                        | Opcode::WSConnect
                        | Opcode::WSSend
                        | Opcode::WSPoll
                        | Opcode::WSEof
                        | Opcode::WSCloseCode
                        | Opcode::RxMatch
                        | Opcode::GPUAvailable
                        | Opcode::TParse
                        | Opcode::HttpStatus
                        | Opcode::SQLExec
                        | Opcode::SQLId
                        | Opcode::SQLTxBegin
                        | Opcode::SQLTxExec
                        | Opcode::SQLTxCommit
                        | Opcode::SQLTxRollback
                        | Opcode::UIChecked
                        | Opcode::RespHeader
                        | Opcode::ArgCount,
                    ) => Ok(ValType::Int),

                    _ => Err(CodegenError::CompileError(
                        "Invalid expression in value context".to_string(),
                    )),
                }
            }
            _ => Err(CodegenError::CompileError(
                "Invalid atom in expression position".to_string(),
            )),
        }
    }

    pub(super) fn declare_var(
        var_name: String,
        ty: ValType,
        scope: &mut HashMap<String, ValType>,
        locals: &mut HashMap<String, ValType>,
    ) -> Result<(), CodegenError> {
        if let Some(&prev_ty) = scope.get(&var_name) {
            if prev_ty == ty {
                return Ok(());
            }
            if (prev_ty == ValType::Vec && ty == ValType::DynVec)
                || (prev_ty == ValType::DynVec && ty == ValType::Vec)
            {
                scope.insert(var_name.clone(), ValType::DynVec);
                if locals.contains_key(&var_name) {
                    locals.insert(var_name, ValType::DynVec);
                }
                return Ok(());
            }
            if (prev_ty == ValType::Map && ty == ValType::DynMap)
                || (prev_ty == ValType::DynMap && ty == ValType::Map)
            {
                scope.insert(var_name.clone(), ValType::DynMap);
                if locals.contains_key(&var_name) {
                    locals.insert(var_name, ValType::DynMap);
                }
                return Ok(());
            }
            return Err(CodegenError::CompileError(format!(
                "Variable '{}' cannot change type from {:?} to {:?}",
                var_name, prev_ty, ty
            )));
        }
        scope.insert(var_name.clone(), ty);
        locals.insert(var_name, ty);
        Ok(())
    }

    pub(super) fn collect_locals(
        expr: &Expr,
        fn_sigs: &HashMap<String, FnSig>,
        structs: &HashMap<String, StructInfo>,
        scope: &mut HashMap<String, ValType>,
        locals: &mut HashMap<String, ValType>,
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
                Expr::Atom(Opcode::Try) => return Ok(()),
                Expr::Atom(Opcode::Set) => {
                    if list.len() != 3 {
                        return Err(CodegenError::CompileError(
                            "Malformed Set: expected (Set var expr)".to_string(),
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
                    let val_ty =
                        Self::infer_expr_type(&list[2], fn_sigs, scope, structs, depth + 1)?;
                    Self::declare_var(var_name, val_ty, scope, locals)?;
                }
                Expr::Atom(Opcode::Arr) => {
                    if list.len() != 3 {
                        return Err(CodegenError::CompileError(
                            "Malformed Arr: expected (Arr name size)".to_string(),
                        ));
                    }
                    let var_name = match &list[1] {
                        Expr::Ident(s) => {
                            validate_ident(s)?;
                            s.clone()
                        }
                        _ => {
                            return Err(CodegenError::CompileError(
                                "Arr name must be an identifier".to_string(),
                            ))
                        }
                    };
                    Self::declare_var(var_name, ValType::Arr, scope, locals)?;
                }
                Expr::Atom(Opcode::VecNew) => {
                    if list.len() != 2 {
                        return Err(CodegenError::CompileError(
                            "Malformed Vec: expected (Vec name)".to_string(),
                        ));
                    }
                    let var_name = match &list[1] {
                        Expr::Ident(s) => {
                            validate_ident(s)?;
                            s.clone()
                        }
                        _ => {
                            return Err(CodegenError::CompileError(
                                "Vec name must be an identifier".to_string(),
                            ))
                        }
                    };
                    if let Some(&prev) = scope.get(&var_name) {
                        if prev != ValType::Vec && prev != ValType::DynVec {
                            scope.insert(var_name.clone(), ValType::Vec);
                            locals.insert(var_name, ValType::Vec);
                        }
                    } else {
                        scope.insert(var_name.clone(), ValType::Vec);
                        locals.insert(var_name, ValType::Vec);
                    }
                }
                Expr::Atom(Opcode::Push) if list.len() == 3 => {
                    if let Expr::Ident(vname) = &list[1] {
                        validate_ident(vname)?;
                        let ety =
                            Self::infer_expr_type(&list[2], fn_sigs, scope, structs, depth + 1)?;
                        if ety != ValType::Int && scope.get(vname) == Some(&ValType::Vec) {
                            scope.insert(vname.clone(), ValType::DynVec);
                            if locals.contains_key(vname) {
                                locals.insert(vname.clone(), ValType::DynVec);
                            }
                        }
                    }
                }
                Expr::Atom(Opcode::VSet) if list.len() == 4 => {
                    if let Expr::Ident(vname) = &list[1] {
                        validate_ident(vname)?;
                        let ety =
                            Self::infer_expr_type(&list[3], fn_sigs, scope, structs, depth + 1)?;
                        if ety != ValType::Int && scope.get(vname) == Some(&ValType::Vec) {
                            scope.insert(vname.clone(), ValType::DynVec);
                            if locals.contains_key(vname) {
                                locals.insert(vname.clone(), ValType::DynVec);
                            }
                        }
                    }
                }
                Expr::Atom(Opcode::MapNew) => {
                    if list.len() != 2 {
                        return Err(CodegenError::CompileError(
                            "Malformed Map: expected (Map name)".to_string(),
                        ));
                    }
                    let var_name = match &list[1] {
                        Expr::Ident(s) => {
                            validate_ident(s)?;
                            s.clone()
                        }
                        _ => {
                            return Err(CodegenError::CompileError(
                                "Map name must be an identifier".to_string(),
                            ))
                        }
                    };
                    if let Some(&prev) = scope.get(&var_name) {
                        if prev != ValType::Map && prev != ValType::DynMap {
                            scope.insert(var_name.clone(), ValType::Map);
                            locals.insert(var_name, ValType::Map);
                        }
                    } else {
                        scope.insert(var_name.clone(), ValType::Map);
                        locals.insert(var_name, ValType::Map);
                    }
                }
                Expr::Atom(Opcode::MSet) if list.len() == 4 => {
                    if let Expr::Ident(mname) = &list[1] {
                        validate_ident(mname)?;
                        let vty =
                            Self::infer_expr_type(&list[3], fn_sigs, scope, structs, depth + 1)?;
                        if vty != ValType::Str && scope.get(mname) == Some(&ValType::Map) {
                            scope.insert(mname.clone(), ValType::DynMap);
                            if locals.contains_key(mname) {
                                locals.insert(mname.clone(), ValType::DynMap);
                            }
                        }
                    }
                }
                Expr::Atom(Opcode::Accept) => {
                    if list.len() != 3 {
                        return Err(CodegenError::CompileError(
                            "Malformed A (Accept): expected (A sock var)".to_string(),
                        ));
                    }
                    let var_name = match &list[2] {
                        Expr::Ident(s) => {
                            validate_ident(s)?;
                            s.clone()
                        }
                        _ => {
                            return Err(CodegenError::CompileError(
                                "Accept target must be an identifier".to_string(),
                            ))
                        }
                    };
                    Self::declare_var(var_name, ValType::Int, scope, locals)?;
                }
                Expr::Atom(Opcode::UILabel) if list.len() == 7 => {
                    if let Expr::Ident(s) = &list[1] {
                        validate_ident(s)?;
                        Self::declare_var(s.clone(), ValType::Int, scope, locals)?;
                    }
                }
                Expr::Atom(Opcode::UIInput | Opcode::UIText) if list.len() == 7 => {
                    let var_name = match &list[1] {
                        Expr::Ident(s) => {
                            validate_ident(s)?;
                            s.clone()
                        }
                        _ => {
                            return Err(CodegenError::CompileError(
                                "UI widget target must be an identifier".to_string(),
                            ))
                        }
                    };
                    Self::declare_var(var_name, ValType::Int, scope, locals)?;
                }
                Expr::Atom(Opcode::UICheck) if list.len() >= 8 => {
                    let var_name = match &list[1] {
                        Expr::Ident(s) => {
                            validate_ident(s)?;
                            s.clone()
                        }
                        _ => {
                            return Err(CodegenError::CompileError(
                                "UICheck target must be an identifier".to_string(),
                            ))
                        }
                    };
                    Self::declare_var(var_name, ValType::Int, scope, locals)?;
                }
                Expr::Atom(Opcode::UIList) if list.len() >= 6 => {
                    let var_name = match &list[1] {
                        Expr::Ident(s) => {
                            validate_ident(s)?;
                            s.clone()
                        }
                        _ => {
                            return Err(CodegenError::CompileError(
                                "UIList target must be an identifier".to_string(),
                            ))
                        }
                    };
                    Self::declare_var(var_name, ValType::Int, scope, locals)?;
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
                                "Each variable must be an identifier".to_string(),
                            ))
                        }
                    };
                    let cty = Self::infer_expr_type(&list[2], fn_sigs, scope, structs, depth + 1)?;
                    let elem_ty = match cty {
                        ValType::Vec => ValType::Int,
                        ValType::Map | ValType::DynMap => ValType::Str,
                        ValType::DynVec | ValType::Dyn => ValType::Dyn,
                        _ => {
                            return Err(CodegenError::CompileError(
                                "Each collection must be Vec, Map, or Dyn".to_string(),
                            ))
                        }
                    };
                    Self::declare_var(var_name, elem_ty, scope, locals)?;
                    for item in &list[3..] {
                        Self::collect_locals(item, fn_sigs, structs, scope, locals, depth + 1)?;
                    }
                }
                Expr::Atom(Opcode::Thread | Opcode::UIButton) => {
                    // Isolated callback / thread scope handles its own callback-only locals
                }
                Expr::Atom(Opcode::If) => {
                    for item in &list[2..] {
                        Self::collect_locals(item, fn_sigs, structs, scope, locals, depth + 1)?;
                    }
                }
                Expr::Atom(Opcode::While) => {
                    for item in &list[2..] {
                        Self::collect_locals(item, fn_sigs, structs, scope, locals, depth + 1)?;
                    }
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
                                "For variable must be an identifier".to_string(),
                            ))
                        }
                    };
                    Self::declare_var(var_name, ValType::Int, scope, locals)?;
                    for item in &list[4..] {
                        Self::collect_locals(item, fn_sigs, structs, scope, locals, depth + 1)?;
                    }
                }
                Expr::Atom(Opcode::Loop | Opcode::Do) => {
                    for item in &list[1..] {
                        Self::collect_locals(item, fn_sigs, structs, scope, locals, depth + 1)?;
                    }
                }
                Expr::Atom(Opcode::Serve | Opcode::ServeTLS | Opcode::Route) => {
                    // Concurrent Serve workers & Routes manage isolated request/route scopes
                }
                Expr::Atom(Opcode::Win) if list.len() > 4 => {
                    for item in &list[4..] {
                        Self::collect_locals(item, fn_sigs, structs, scope, locals, depth + 1)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}
