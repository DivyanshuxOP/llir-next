//! Function, struct, and call-site type analysis for code generation.
use super::*;

impl Compiler {
    pub(super) fn parse_fn_header<'a>(
        list: &'a [Expr],
        structs: &HashMap<String, StructInfo>,
    ) -> Result<FnHeader<'a>, CodegenError> {
        if list.len() < 4 {
            return Err(CodegenError::CompileError(
                "Malformed Fn: expected (Fn name (params...) body...)".to_string(),
            ));
        }
        let fn_name = match &list[1] {
            Expr::Ident(s) => {
                validate_ident(s)?;
                s.clone()
            }
            _ => {
                return Err(CodegenError::CompileError(
                    "Fn name must be a valid identifier".to_string(),
                ))
            }
        };
        let mut params = Vec::new();
        let mut seen = HashSet::new();
        match &list[2] {
            Expr::List(plist) => {
                for p in plist {
                    match p {
                        Expr::Ident(pname) => {
                            validate_ident(pname)?;
                            if !seen.insert(pname.clone()) {
                                return Err(CodegenError::CompileError(format!(
                                    "Duplicate parameter '{}' in Fn '{}'",
                                    pname, fn_name
                                )));
                            }
                            params.push((pname.clone(), None));
                        }
                        Expr::List(pair) if pair.len() == 2 => {
                            let pname = match &pair[0] {
                                Expr::Ident(s) => {
                                    validate_ident(s)?;
                                    s.clone()
                                }
                                _ => {
                                    return Err(CodegenError::CompileError(format!(
                                        "Invalid typed parameter in Fn '{}'",
                                        fn_name
                                    )))
                                }
                            };
                            if !seen.insert(pname.clone()) {
                                return Err(CodegenError::CompileError(format!(
                                    "Duplicate parameter '{}' in Fn '{}'",
                                    pname, fn_name
                                )));
                            }
                            let pty =
                                Self::parse_type_hint(&pair[1], structs).ok_or_else(|| {
                                    CodegenError::CompileError(format!(
                                        "Unknown parameter type annotation in Fn '{}'",
                                        fn_name
                                    ))
                                })?;
                            params.push((pname, Some(pty)));
                        }
                        _ => {
                            return Err(CodegenError::CompileError(format!(
                                "Fn '{}' parameters must be identifiers",
                                fn_name
                            )))
                        }
                    }
                }
            }
            _ => {
                return Err(CodegenError::CompileError(format!(
                    "Fn '{}' parameter list must be parenthesized",
                    fn_name
                )))
            }
        }
        let (ret_type, body_start) = if list.len() >= 5 && list[3] == Expr::Ident("->".to_string())
        {
            let ty = Self::parse_type_hint(&list[4], structs).ok_or_else(|| {
                CodegenError::CompileError("Unknown function return type annotation".to_string())
            })?;
            (Some(ty), 5)
        } else {
            (None, 3)
        };
        Ok(FnHeader {
            name: fn_name,
            params,
            return_type: ret_type,
            body: &list[body_start..],
        })
    }

    pub(super) fn parse_type_hint(
        e: &Expr,
        structs: &HashMap<String, StructInfo>,
    ) -> Option<ValType> {
        match e {
            Expr::Atom(Opcode::IntCast) => Some(ValType::Int),
            Expr::Atom(Opcode::FltCast) => Some(ValType::Flt),
            Expr::Atom(Opcode::Str) => Some(ValType::Str),
            Expr::Atom(Opcode::VecNew) => Some(ValType::DynVec),
            Expr::Atom(Opcode::MapNew) => Some(ValType::DynMap),
            Expr::Atom(Opcode::Result) => Some(ValType::Result),
            Expr::Ident(s) => match s.as_str() {
                "Int" | "int" => Some(ValType::Int),
                "Flt" | "flt" | "Float" => Some(ValType::Flt),
                "Str" | "str" => Some(ValType::Str),
                "Vec" | "vec" => Some(ValType::DynVec),
                "Map" | "map" => Some(ValType::DynMap),
                "Dyn" | "Val" | "dyn" => Some(ValType::Dyn),
                "Result" | "result" => Some(ValType::Result),
                "Void" | "void" => Some(ValType::Void),
                _ => structs.get(s).map(|info| ValType::Struct(info.id)),
            },
            _ => None,
        }
    }

    pub(super) fn collect_struct_declarations(
        program: &Program,
    ) -> Result<HashMap<String, StructInfo>, CodegenError> {
        let mut structs = HashMap::new();
        for expr in &program.exprs {
            let Expr::List(list) = expr else { continue };
            if list.first() != Some(&Expr::Atom(Opcode::Struct)) {
                continue;
            }
            if list.len() != 3 {
                return Err(CodegenError::CompileError(
                    "Struct expects (Struct Name ((field Type) ...))".to_string(),
                ));
            }
            let name = match &list[1] {
                Expr::Ident(name) => {
                    validate_ident(name)?;
                    name.clone()
                }
                _ => {
                    return Err(CodegenError::CompileError(
                        "Struct name must be an identifier".to_string(),
                    ))
                }
            };
            if structs.contains_key(&name) {
                return Err(CodegenError::CompileError(format!(
                    "Duplicate Struct declaration '{}'",
                    name
                )));
            }
            let fields = match &list[2] {
                Expr::List(items) if !items.is_empty() => items,
                _ => {
                    return Err(CodegenError::CompileError(format!(
                        "Struct '{}' requires at least one field",
                        name
                    )))
                }
            };
            if fields.len() > 256 {
                return Err(CodegenError::CompileError(format!(
                    "Struct '{}' cannot exceed 256 fields",
                    name
                )));
            }
            let mut parsed = Vec::with_capacity(fields.len());
            let mut seen = HashSet::new();
            for field in fields {
                let Expr::List(pair) = field else {
                    return Err(CodegenError::CompileError(format!(
                        "Malformed field in Struct '{}'",
                        name
                    )));
                };
                if pair.len() != 2 {
                    return Err(CodegenError::CompileError(format!(
                        "Malformed field in Struct '{}'",
                        name
                    )));
                }
                let fname = match &pair[0] {
                    Expr::Ident(fname) => {
                        validate_ident(fname)?;
                        fname.clone()
                    }
                    _ => {
                        return Err(CodegenError::CompileError(format!(
                            "Invalid field name in Struct '{}'",
                            name
                        )))
                    }
                };
                if !seen.insert(fname.clone()) {
                    return Err(CodegenError::CompileError(format!(
                        "Duplicate field '{}' in Struct '{}'",
                        fname, name
                    )));
                }
                let fty = Self::parse_type_hint(&pair[1], &structs)
                    .filter(|ty| matches!(ty, ValType::Int | ValType::Flt | ValType::Str))
                    .ok_or_else(|| {
                        CodegenError::CompileError(format!(
                            "Struct '{}' fields must be Int, Flt, or Str",
                            name
                        ))
                    })?;
                parsed.push(StructField {
                    name: fname,
                    ty: fty,
                });
            }
            let id = u32::try_from(structs.len() + 1).map_err(|_| {
                CodegenError::CompileError("Too many Struct declarations".to_string())
            })?;
            structs.insert(
                name.clone(),
                StructInfo {
                    id,
                    name,
                    fields: parsed,
                },
            );
        }
        Ok(structs)
    }

    pub(super) fn collect_enum_declarations(
        program: &Program,
    ) -> Result<HashMap<String, EnumInfo>, CodegenError> {
        let mut enums = HashMap::new();
        let empty_structs = HashMap::new();
        for expr in &program.exprs {
            let Expr::List(list) = expr else { continue };
            if list.first() != Some(&Expr::Atom(Opcode::Enum)) {
                continue;
            }
            if list.len() < 3 {
                return Err(CodegenError::CompileError(
                    "Enum expects (Enum Name (Variant [Type...]) ...)".to_string(),
                ));
            }
            let name = match &list[1] {
                Expr::Ident(name) => {
                    validate_ident(name)?;
                    name.clone()
                }
                _ => {
                    return Err(CodegenError::CompileError(
                        "Enum name must be an identifier".to_string(),
                    ))
                }
            };
            if enums.contains_key(&name) {
                return Err(CodegenError::CompileError(format!(
                    "Duplicate Enum declaration '{}'",
                    name
                )));
            }
            let mut variants = HashMap::new();
            let mut variant_order = Vec::new();
            for (tag_idx, vexpr) in list[2..].iter().enumerate() {
                let Expr::List(vitems) = vexpr else {
                    return Err(CodegenError::CompileError(format!(
                        "Enum '{}' variant must be a list (VariantName [Type...])",
                        name
                    )));
                };
                if vitems.is_empty() {
                    return Err(CodegenError::CompileError(format!(
                        "Empty variant in Enum '{}'",
                        name
                    )));
                }
                let vname = match &vitems[0] {
                    Expr::Ident(vname) => {
                        validate_ident(vname)?;
                        vname.clone()
                    }
                    _ => {
                        return Err(CodegenError::CompileError(format!(
                            "Enum '{}' variant name must be an identifier",
                            name
                        )))
                    }
                };
                if variants.contains_key(&vname) {
                    return Err(CodegenError::CompileError(format!(
                        "Duplicate variant '{}' in Enum '{}'",
                        vname, name
                    )));
                }
                let mut fields = Vec::with_capacity(vitems.len() - 1);
                for ty_expr in &vitems[1..] {
                    let fty = Self::parse_type_hint(ty_expr, &empty_structs)
                        .filter(|ty| {
                            matches!(
                                ty,
                                ValType::Int
                                    | ValType::Flt
                                    | ValType::Str
                                    | ValType::Dyn
                                    | ValType::DynVec
                                    | ValType::DynMap
                            )
                        })
                        .ok_or_else(|| {
                            CodegenError::CompileError(format!(
                                "Enum '{}' variant '{}' payload types must be Int, Flt, Str, Dyn, DynVec, or DynMap",
                                name, vname
                            ))
                        })?;
                    fields.push(fty);
                }
                let tag = i32::try_from(tag_idx).map_err(|_| {
                    CodegenError::CompileError(format!("Too many variants in Enum '{}'", name))
                })?;
                variant_order.push(vname.clone());
                variants.insert(
                    vname.clone(),
                    EnumVariantInfo {
                        name: vname,
                        tag,
                        fields,
                    },
                );
            }
            enums.insert(
                name.clone(),
                EnumInfo {
                    name,
                    variants,
                    variant_order,
                },
            );
        }
        Ok(enums)
    }

    pub(super) fn hint_param_from_expr(
        expr: &Expr,
        expected: ValType,
        param_names: &HashSet<String>,
        hints: &mut HashMap<String, ValType>,
    ) {
        if let Expr::Ident(name) = expr {
            if param_names.contains(name) {
                let merged = merge_val_types(hints.get(name).copied(), expected);
                hints.insert(name.clone(), merged);
            }
        }
    }

    pub(super) fn scan_fn_body_param_hints(
        expr: &Expr,
        param_names: &HashSet<String>,
        fn_sigs: &HashMap<String, FnSig>,
        hints: &mut HashMap<String, ValType>,
        depth: usize,
    ) {
        if depth > MAX_CODEGEN_DEPTH {
            return;
        }
        if let Expr::List(list) = expr {
            if list.is_empty() {
                return;
            }
            match &list[0] {
                Expr::Atom(Opcode::Cat) => {
                    for arg in &list[1..] {
                        Self::hint_param_from_expr(arg, ValType::Str, param_names, hints);
                    }
                }
                Expr::Atom(
                    Opcode::Len
                    | Opcode::Trim
                    | Opcode::Lower
                    | Opcode::Upper
                    | Opcode::UrlEnc
                    | Opcode::UrlDec
                    | Opcode::HttpRespHeader
                    | Opcode::FileRead
                    | Opcode::KVGet
                    | Opcode::JDec
                    | Opcode::Split
                    | Opcode::Words,
                ) => {
                    for arg in &list[1..] {
                        Self::hint_param_from_expr(arg, ValType::Str, param_names, hints);
                    }
                }
                Expr::Atom(
                    Opcode::EqS
                    | Opcode::EqSCT
                    | Opcode::Has
                    | Opcode::Starts
                    | Opcode::Ends
                    | Opcode::Idx
                    | Opcode::FileWrite
                    | Opcode::KVSet
                    | Opcode::MsgBox
                    | Opcode::JGet
                    | Opcode::JPath,
                ) => {
                    for (arg_i, arg) in list[1..].iter().enumerate() {
                        if matches!(list[0], Expr::Atom(Opcode::JGet | Opcode::JPath)) && arg_i == 0
                        {
                            continue;
                        }
                        Self::hint_param_from_expr(arg, ValType::Str, param_names, hints);
                    }
                }
                Expr::Atom(Opcode::SubStr) => {
                    if list.len() >= 2 {
                        Self::hint_param_from_expr(&list[1], ValType::Str, param_names, hints);
                    }
                    for arg in list.iter().skip(2) {
                        Self::hint_param_from_expr(arg, ValType::Int, param_names, hints);
                    }
                }
                Expr::Atom(Opcode::Rep) => {
                    for arg in list.iter().skip(1).take(3) {
                        Self::hint_param_from_expr(arg, ValType::Str, param_names, hints);
                    }
                }
                Expr::Atom(Opcode::MGet | Opcode::MDel | Opcode::MHas) if list.len() >= 3 => {
                    Self::hint_param_from_expr(&list[1], ValType::Map, param_names, hints);
                    Self::hint_param_from_expr(&list[2], ValType::Str, param_names, hints);
                }
                Expr::Atom(Opcode::MSet) if list.len() >= 4 => {
                    Self::hint_param_from_expr(&list[2], ValType::Str, param_names, hints);
                }
                Expr::Atom(Opcode::MKeys) if list.len() >= 2 => {
                    Self::hint_param_from_expr(&list[1], ValType::Map, param_names, hints);
                }
                Expr::Atom(Opcode::Push | Opcode::VLen | Opcode::Join) if list.len() >= 2 => {
                    Self::hint_param_from_expr(&list[1], ValType::DynVec, param_names, hints);
                }
                Expr::Atom(Opcode::VGet | Opcode::VSet) if list.len() >= 3 => {
                    Self::hint_param_from_expr(&list[1], ValType::Vec, param_names, hints);
                    Self::hint_param_from_expr(&list[2], ValType::Int, param_names, hints);
                }
                Expr::Atom(Opcode::Resp) => {
                    if list.len() == 5 {
                        Self::hint_param_from_expr(&list[1], ValType::Int, param_names, hints);
                        Self::hint_param_from_expr(&list[2], ValType::Int, param_names, hints);
                        Self::hint_param_from_expr(&list[3], ValType::Str, param_names, hints);
                        Self::hint_param_from_expr(&list[4], ValType::Str, param_names, hints);
                    } else if list.len() == 4 {
                        Self::hint_param_from_expr(&list[1], ValType::Int, param_names, hints);
                        Self::hint_param_from_expr(&list[2], ValType::Str, param_names, hints);
                        Self::hint_param_from_expr(&list[3], ValType::Str, param_names, hints);
                    }
                }
                Expr::Atom(Opcode::Http) => {
                    for arg in list.iter().skip(1).take(3) {
                        Self::hint_param_from_expr(arg, ValType::Str, param_names, hints);
                    }
                }
                Expr::Atom(Opcode::SQL | Opcode::SQLExec) => {
                    if list.len() >= 3 {
                        Self::hint_param_from_expr(&list[1], ValType::Str, param_names, hints);
                        Self::hint_param_from_expr(&list[2], ValType::Str, param_names, hints);
                    }
                }
                Expr::Atom(Opcode::SQLTxBegin) if list.len() >= 2 => {
                    Self::hint_param_from_expr(&list[1], ValType::Str, param_names, hints);
                }
                Expr::Atom(Opcode::SQLTxExec | Opcode::SQLTxQuery) if list.len() >= 3 => {
                    Self::hint_param_from_expr(&list[1], ValType::Int, param_names, hints);
                    Self::hint_param_from_expr(&list[2], ValType::Str, param_names, hints);
                }
                Expr::Atom(Opcode::SQLTxCommit | Opcode::SQLTxRollback) if list.len() >= 2 => {
                    Self::hint_param_from_expr(&list[1], ValType::Int, param_names, hints);
                }
                Expr::Atom(Opcode::Bind) if list.len() >= 4 => {
                    Self::hint_param_from_expr(&list[1], ValType::Int, param_names, hints);
                    Self::hint_param_from_expr(&list[2], ValType::Str, param_names, hints);
                    Self::hint_param_from_expr(&list[3], ValType::Int, param_names, hints);
                }
                Expr::Atom(Opcode::Listen | Opcode::Close | Opcode::ReadReq | Opcode::Sleep)
                    if list.len() >= 2 =>
                {
                    Self::hint_param_from_expr(&list[1], ValType::Int, param_names, hints);
                }
                Expr::Atom(
                    Opcode::SHA256
                    | Opcode::B64Enc
                    | Opcode::B64Dec
                    | Opcode::WSConnect
                    | Opcode::FileExists
                    | Opcode::Mkdir
                    | Opcode::DirList
                    | Opcode::CSVDec,
                ) => {
                    if list.len() >= 2 {
                        Self::hint_param_from_expr(&list[1], ValType::Str, param_names, hints);
                    }
                }
                Expr::Atom(Opcode::RxMatch | Opcode::RxFind | Opcode::RxRep) => {
                    for arg in list.iter().skip(1).take(3) {
                        Self::hint_param_from_expr(arg, ValType::Str, param_names, hints);
                    }
                }
                Expr::Atom(Opcode::CSVEnc) if list.len() >= 2 => {
                    Self::hint_param_from_expr(&list[1], ValType::DynVec, param_names, hints);
                }
                Expr::Atom(Opcode::HMAC | Opcode::FileAppend) => {
                    if list.len() >= 3 {
                        Self::hint_param_from_expr(&list[1], ValType::Str, param_names, hints);
                        Self::hint_param_from_expr(&list[2], ValType::Str, param_names, hints);
                    }
                }
                Expr::Atom(
                    Opcode::WSSend
                    | Opcode::WSRecv
                    | Opcode::WSPoll
                    | Opcode::WSEof
                    | Opcode::WSCloseCode
                    | Opcode::WSClose,
                ) if list.len() >= 2 => {
                    Self::hint_param_from_expr(&list[1], ValType::Int, param_names, hints);
                    if matches!(list[0], Expr::Atom(Opcode::WSSend)) && list.len() >= 3 {
                        Self::hint_param_from_expr(&list[2], ValType::Str, param_names, hints);
                    }
                    if matches!(list[0], Expr::Atom(Opcode::WSPoll)) && list.len() >= 3 {
                        Self::hint_param_from_expr(&list[2], ValType::Int, param_names, hints);
                    }
                }
                Expr::Atom(Opcode::Round) if list.len() >= 2 => {
                    Self::hint_param_from_expr(&list[1], ValType::Flt, param_names, hints);
                    if list.len() >= 3 {
                        Self::hint_param_from_expr(&list[2], ValType::Int, param_names, hints);
                    }
                }
                Expr::Atom(Opcode::TFmt) if list.len() >= 3 => {
                    Self::hint_param_from_expr(&list[1], ValType::Int, param_names, hints);
                    Self::hint_param_from_expr(&list[2], ValType::Str, param_names, hints);
                }
                Expr::Atom(Opcode::TParse) if list.len() >= 2 => {
                    for arg in &list[1..] {
                        Self::hint_param_from_expr(arg, ValType::Str, param_names, hints);
                    }
                }
                Expr::Atom(Opcode::Mod) if list.len() == 3 => {
                    Self::hint_param_from_expr(&list[1], ValType::Int, param_names, hints);
                    Self::hint_param_from_expr(&list[2], ValType::Int, param_names, hints);
                }
                Expr::Atom(
                    Opcode::Add
                    | Opcode::Sub
                    | Opcode::Mul
                    | Opcode::Div
                    | Opcode::Eq
                    | Opcode::Neq
                    | Opcode::Lt
                    | Opcode::Lte
                    | Opcode::Gt
                    | Opcode::Gte,
                ) if list.len() == 3 => {
                    let is_flt = matches!(list[1], Expr::Atom(Opcode::ConstF64(_)))
                        || matches!(list[2], Expr::Atom(Opcode::ConstF64(_)));
                    let expected = if is_flt { ValType::Flt } else { ValType::Int };
                    Self::hint_param_from_expr(&list[1], expected, param_names, hints);
                    Self::hint_param_from_expr(&list[2], expected, param_names, hints);
                }
                Expr::Atom(Opcode::Call) if list.len() >= 2 => {
                    if let Expr::Ident(target) = &list[1] {
                        if let Some(sig) = fn_sigs.get(target) {
                            for (arg, (_, pty)) in list[2..].iter().zip(&sig.params) {
                                Self::hint_param_from_expr(arg, *pty, param_names, hints);
                            }
                        }
                    }
                }
                _ => {}
            }
            for item in list {
                Self::scan_fn_body_param_hints(item, param_names, fn_sigs, hints, depth + 1);
            }
        }
    }

    pub(super) fn scan_call_site_arg_hints(
        expr: &Expr,
        fn_sigs: &HashMap<String, FnSig>,
        structs: &HashMap<String, StructInfo>,
        scope: &HashMap<String, ValType>,
        call_hints: &mut HashMap<(String, usize), ValType>,
        depth: usize,
    ) {
        if depth > MAX_CODEGEN_DEPTH {
            return;
        }
        if let Expr::List(list) = expr {
            if list.is_empty() {
                return;
            }
            if list[0] == Expr::Atom(Opcode::Fn) {
                if list.len() >= 4 {
                    if let Ok(FnHeader { params, body, .. }) = Self::parse_fn_header(list, structs)
                    {
                        let mut fscope = HashMap::new();
                        if let Expr::Ident(fn_name) = &list[1] {
                            if let Some(sig) = fn_sigs.get(fn_name) {
                                for (pname, pty) in &sig.params {
                                    fscope.insert(pname.clone(), *pty);
                                }
                            } else {
                                for (pname, pty_opt) in params {
                                    if let Some(t) = pty_opt {
                                        fscope.insert(pname, t);
                                    }
                                }
                            }
                        }
                        let mut flocals = HashMap::new();
                        for b in body {
                            let _ = Self::collect_locals(
                                b,
                                fn_sigs,
                                structs,
                                &mut fscope,
                                &mut flocals,
                                0,
                            );
                        }
                        for b in body {
                            Self::scan_call_site_arg_hints(
                                b,
                                fn_sigs,
                                structs,
                                &fscope,
                                call_hints,
                                depth + 1,
                            );
                        }
                    }
                }
                return;
            }
            if list[0] == Expr::Atom(Opcode::Route) && list.len() >= 4 {
                let mut rscope = scope.clone();
                let mut rlocals = HashMap::new();
                for item in &list[3..] {
                    let _ =
                        Self::collect_locals(item, fn_sigs, structs, &mut rscope, &mut rlocals, 0);
                }
                for item in &list[3..] {
                    Self::scan_call_site_arg_hints(
                        item,
                        fn_sigs,
                        structs,
                        &rscope,
                        call_hints,
                        depth + 1,
                    );
                }
                return;
            }
            if list[0] == Expr::Atom(Opcode::Call) && list.len() >= 2 {
                if let Expr::Ident(target) = &list[1] {
                    for (idx, arg) in list[2..].iter().enumerate() {
                        if let Ok(ty) =
                            Self::infer_expr_type(arg, fn_sigs, scope, structs, depth + 1)
                        {
                            let merged = merge_val_types(
                                call_hints.get(&(target.clone(), idx)).copied(),
                                ty,
                            );
                            call_hints.insert((target.clone(), idx), merged);
                        }
                    }
                }
            }
            for item in list {
                Self::scan_call_site_arg_hints(
                    item,
                    fn_sigs,
                    structs,
                    scope,
                    call_hints,
                    depth + 1,
                );
            }
        }
    }

    pub(super) fn scan_fn_used_as_value(
        expr: &Expr,
        used_as_val: &mut HashSet<String>,
        in_stmt: bool,
        depth: usize,
    ) {
        if depth > MAX_CODEGEN_DEPTH {
            return;
        }
        if let Expr::List(list) = expr {
            if list.is_empty() {
                return;
            }
            match &list[0] {
                Expr::Atom(Opcode::Call) if list.len() >= 2 => {
                    if !in_stmt {
                        if let Expr::Ident(fname) = &list[1] {
                            used_as_val.insert(fname.clone());
                        }
                    }
                    for item in &list[2..] {
                        Self::scan_fn_used_as_value(item, used_as_val, false, depth + 1);
                    }
                }
                Expr::Atom(Opcode::Fn) if list.len() >= 4 => {
                    for item in &list[3..] {
                        Self::scan_fn_used_as_value(item, used_as_val, true, depth + 1);
                    }
                }
                Expr::Atom(Opcode::If) if list.len() >= 3 => {
                    Self::scan_fn_used_as_value(&list[1], used_as_val, false, depth + 1);
                    for item in &list[2..] {
                        Self::scan_fn_used_as_value(item, used_as_val, in_stmt, depth + 1);
                    }
                }
                Expr::Atom(Opcode::While) if list.len() >= 3 => {
                    Self::scan_fn_used_as_value(&list[1], used_as_val, false, depth + 1);
                    for item in &list[2..] {
                        Self::scan_fn_used_as_value(item, used_as_val, true, depth + 1);
                    }
                }
                Expr::Atom(Opcode::For) if list.len() >= 5 => {
                    Self::scan_fn_used_as_value(&list[2], used_as_val, false, depth + 1);
                    Self::scan_fn_used_as_value(&list[3], used_as_val, false, depth + 1);
                    for item in &list[4..] {
                        Self::scan_fn_used_as_value(item, used_as_val, true, depth + 1);
                    }
                }
                Expr::Atom(Opcode::Loop | Opcode::Do) => {
                    for item in &list[1..] {
                        Self::scan_fn_used_as_value(item, used_as_val, true, depth + 1);
                    }
                }
                Expr::Atom(Opcode::Route | Opcode::UIButton) => {
                    for item in &list[1..] {
                        Self::scan_fn_used_as_value(item, used_as_val, true, depth + 1);
                    }
                }
                Expr::Atom(Opcode::Serve | Opcode::Win) => {
                    for item in &list[1..] {
                        Self::scan_fn_used_as_value(item, used_as_val, true, depth + 1);
                    }
                }
                Expr::Atom(Opcode::Each) if list.len() >= 4 => {
                    Self::scan_fn_used_as_value(&list[2], used_as_val, false, depth + 1);
                    for item in &list[3..] {
                        Self::scan_fn_used_as_value(item, used_as_val, true, depth + 1);
                    }
                }
                Expr::Atom(Opcode::Thread) => {
                    for item in &list[1..] {
                        Self::scan_fn_used_as_value(item, used_as_val, true, depth + 1);
                    }
                }
                Expr::Atom(Opcode::Set) if list.len() == 3 => {
                    Self::scan_fn_used_as_value(&list[2], used_as_val, false, depth + 1);
                }
                _ => {
                    let child_in_stmt = false;
                    for item in &list[1..] {
                        Self::scan_fn_used_as_value(item, used_as_val, child_in_stmt, depth + 1);
                    }
                }
            }
        }
    }

    pub(super) fn scan_fn_ret_types(
        expr: &Expr,
        fn_sigs: &HashMap<String, FnSig>,
        structs: &HashMap<String, StructInfo>,
        scope: &HashMap<String, ValType>,
        ret_acc: &mut Option<ValType>,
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
            if list[0] == Expr::Atom(Opcode::Ret) {
                let rty = if list.len() == 2 {
                    Self::infer_expr_type(&list[1], fn_sigs, scope, structs, depth + 1)
                        .unwrap_or(ValType::Int)
                } else {
                    ValType::Void
                };
                *ret_acc = Some(merge_val_types(*ret_acc, rty));
                return Ok(());
            }
            if list[0] == Expr::Atom(Opcode::Serve) {
                return Ok(());
            }
            for item in list {
                Self::scan_fn_ret_types(item, fn_sigs, structs, scope, ret_acc, depth + 1)?;
            }
        }
        Ok(())
    }

    pub(super) fn collect_referenced_idents(expr: &Expr, out: &mut HashSet<String>, depth: usize) {
        if depth > MAX_CODEGEN_DEPTH {
            return;
        }
        match expr {
            Expr::Ident(s) => {
                out.insert(s.clone());
            }
            Expr::List(list) if !list.is_empty() => {
                let start = if list[0] == Expr::Atom(Opcode::Call) {
                    2
                } else {
                    1
                };
                for item in list.iter().skip(start) {
                    Self::collect_referenced_idents(item, out, depth + 1);
                }
            }
            _ => {}
        }
    }
}
