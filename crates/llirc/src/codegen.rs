use llir_syntax::ast::{Expr, Opcode, Program};
use llir_syntax::lexer::Span;
use llir_syntax::parser::SpanNode;
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

const MAX_CODEGEN_DEPTH: usize = 128;
const MAX_STATIC_ARR_SIZE: i32 = 10_000_000;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
mod c_syntax;
mod caps;
mod lower_ext;
mod native;
mod route_trie;
mod runtime_cache;
mod runtime_sources;
mod signatures;
mod toolchain;
mod typecheck;

use c_syntax::{
    c_fn_name, c_own_name, c_var_name, escape_c_string, format_c_f64, format_c_i32, validate_ident,
    validate_kv_literal,
};
pub use caps::{Capabilities, OptLevel};

use runtime_sources::{RT_PRELUDE_H, RUNTIME_FWD_H, RUNTIME_MODULES};

#[derive(Debug)]
pub enum CodegenError {
    IoError(std::io::Error),
    CompileError(String),
}

impl std::fmt::Display for CodegenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CodegenError::IoError(e) => write!(f, "I/O error: {}", e),
            CodegenError::CompileError(msg) => write!(f, "{}", msg),
        }
    }
}

fn attach_error_loc(err: CodegenError, span: Option<Span>, ctx_label: &str) -> CodegenError {
    match err {
        CodegenError::CompileError(msg) => {
            if let Some(sp) = span {
                CodegenError::CompileError(format!(
                    "{}:{}: {}: {}",
                    sp.line, sp.col, ctx_label, msg
                ))
            } else {
                CodegenError::CompileError(format!("{}: {}", ctx_label, msg))
            }
        }
        other => other,
    }
}

impl From<std::io::Error> for CodegenError {
    fn from(e: std::io::Error) -> Self {
        CodegenError::IoError(e)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValType {
    Int,
    Flt,
    Str,
    Arr,
    Vec,
    DynVec,
    Map,
    DynMap,
    Dyn,
    Result,
    Struct(u32),
    Void,
}

impl ValType {
    fn c_type(self) -> &'static str {
        match self {
            ValType::Int => "int",
            ValType::Flt => "double",
            ValType::Str => "const char*",
            ValType::Arr => "LlirArr*",
            ValType::Vec => "LlirVec*",
            ValType::DynVec => "LlirDynVec*",
            ValType::Map => "LlirMap*",
            ValType::DynMap => "LlirDynMap*",
            ValType::Dyn => "LlirVal",
            ValType::Result => "LlirVal",
            ValType::Struct(_) => "LlirDynMap*",
            ValType::Void => "void",
        }
    }

    fn is_numeric(self) -> bool {
        matches!(self, ValType::Int | ValType::Flt)
    }
}

#[derive(Debug, Clone)]
struct FnSig {
    params: Vec<(String, ValType)>,
    ret_type: ValType,
}

struct FnHeader<'a> {
    name: String,
    params: Vec<(String, Option<ValType>)>,
    return_type: Option<ValType>,
    body: &'a [Expr],
}

#[derive(Debug, Clone)]
struct StructField {
    name: String,
    ty: ValType,
}

#[derive(Debug, Clone)]
struct StructInfo {
    id: u32,
    name: String,
    fields: Vec<StructField>,
}

struct LoweredExpr {
    code: String,
    ty: ValType,
}

struct UiCbItem {
    id: usize,
    body: Vec<Expr>,
    has_widget_arg: bool,
}

struct ServeWorkerItem {
    id: usize,
    is_tls: bool,
    body: Vec<Expr>,
}

struct LoweringCtx<'a> {
    fn_sigs: &'a HashMap<String, FnSig>,
    structs: &'a HashMap<String, StructInfo>,
    promoted_globals: &'a HashSet<String>,
    promoted_struct_globals: &'a HashSet<String>,
    scope: &'a mut HashMap<String, ValType>,
    thread_idx: &'a mut usize,
    ui_cb_idx: &'a mut usize,
    serve_idx: &'a mut usize,
    loop_idx: &'a mut usize,
    loop_depth: usize,
    loop_arena_active: bool,
    enclosing_body: Option<&'a [Expr]>,
    standalone: bool,
    allow_scratch_reset: bool,
    in_main: bool,
    has_curr_req: bool,
    workers_started: bool,
    serve_done_label: Option<String>,
    in_route: bool,
    fn_ret_type: Option<ValType>,
    fast_path_fn_bodies: Option<&'a HashMap<String, &'a [Expr]>>,
    serve_fast_ids: &'a HashSet<usize>,
}

mod analysis;
use analysis::*;

struct TempFileGuard {
    path: PathBuf,
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn create_unique_temp_file(ext: &str) -> Result<(PathBuf, TempFileGuard), CodegenError> {
    let dir = std::env::temp_dir();
    let pid = std::process::id();
    for _ in 0..64 {
        let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let fname = if ext.is_empty() {
            format!("llir_tmp_{}_{}_{}", pid, nanos, seq)
        } else {
            format!("llir_tmp_{}_{}_{}.{}", pid, nanos, seq, ext)
        };
        let path = dir.join(fname);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => {
                let guard = TempFileGuard { path: path.clone() };
                return Ok((path, guard));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(CodegenError::IoError(e)),
        }
    }
    Err(CodegenError::CompileError(
        "Failed to allocate unique temporary file".to_string(),
    ))
}

fn merge_val_types(a: Option<ValType>, b: ValType) -> ValType {
    match a {
        None => b,
        Some(prev) if prev == b => prev,
        Some(ValType::Void) => b,
        Some(_) if b == ValType::Void => a.unwrap(),
        Some(ValType::Int) if b == ValType::Flt => ValType::Flt,
        Some(ValType::Flt) if b == ValType::Int => ValType::Flt,
        Some(ValType::Vec) if b == ValType::DynVec => ValType::DynVec,
        Some(ValType::DynVec) if b == ValType::Vec => ValType::DynVec,
        Some(ValType::Map) if b == ValType::DynMap => ValType::DynMap,
        Some(ValType::DynMap) if b == ValType::Map => ValType::DynMap,
        Some(_) => ValType::Dyn,
    }
}

fn expr_to_val_code(e: &LoweredExpr) -> Result<String, CodegenError> {
    match e.ty {
        ValType::Dyn => Ok(e.code.clone()),
        ValType::Result => Ok(e.code.clone()),
        ValType::Struct(_) => Err(CodegenError::CompileError(
            "Typed Struct values cannot be boxed into Dyn".to_string(),
        )),
        ValType::Int => Ok(format!("llir_val_int((int64_t)({}))", e.code)),
        ValType::Flt => Ok(format!("llir_val_flt({})", e.code)),
        ValType::Str => Ok(format!("llir_val_str({})", e.code)),
        ValType::DynVec => Ok(format!("llir_val_vec({})", e.code)),
        ValType::DynMap => Ok(format!("llir_val_map({})", e.code)),
        _ => Err(CodegenError::CompileError(format!(
            "Cannot box {:?} into dynamic value",
            e.ty
        ))),
    }
}

fn expr_to_str_code(e: &LoweredExpr) -> Result<String, CodegenError> {
    match e.ty {
        ValType::Str => Ok(e.code.clone()),
        ValType::Int => Ok(format!("llir_int_to_str({})", e.code)),
        ValType::Flt => Ok(format!("llir_flt_to_str({})", e.code)),
        ValType::Dyn => Ok(format!("llir_val_to_str({})", e.code)),
        ValType::DynVec | ValType::DynMap | ValType::Result => {
            Ok(format!("llir_json_encode_val({})", expr_to_val_code(e)?))
        }
        ValType::Map => Ok(format!("llir_json_encode_map({})", e.code)),
        ValType::Vec => Ok(format!("llir_json_encode_vec({})", e.code)),
        _ => Err(CodegenError::CompileError(format!(
            "Cannot convert {:?} to Str",
            e.ty
        ))),
    }
}

fn expr_to_int_cond(e: &LoweredExpr) -> Result<String, CodegenError> {
    match e.ty {
        ValType::Int => Ok(e.code.clone()),
        ValType::Flt => Ok(format!("(({}) != 0.0)", e.code)),
        ValType::Dyn => Ok(format!("llir_val_to_int({})", e.code)),
        ValType::Str => Ok(format!("(({})[0] != '\\0')", e.code)),
        _ => Err(CodegenError::CompileError(format!(
            "Condition must be Int, Flt, Str, or Dyn (got {:?})",
            e.ty
        ))),
    }
}

pub struct Compiler;

#[derive(Debug, Clone, Copy, Default)]
pub struct CompileTimings {
    pub codegen_ns: u128,
    pub analysis_ns: u128,
    pub codegen_setup_ns: u128,
    pub type_inference_ns: u128,
    pub symbol_analysis_ns: u128,
    pub lower_emit_ns: u128,
    pub runtime_cache_ns: u128,
    pub runtime_cache_hit: Option<bool>,
    pub native_compile_link_ns: u128,
    pub native_compiler: Option<&'static str>,
    pub native_linker: Option<&'static str>,
    pub generated_c_bytes: usize,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct EmitPhaseTimings {
    pub analysis_ns: u128,
    pub codegen_setup_ns: u128,
    pub type_inference_ns: u128,
    pub symbol_analysis_ns: u128,
    pub lower_emit_ns: u128,
    pub generated_c_bytes: usize,
}

impl Compiler {
    pub fn emit_native_c(program: &Program) -> Result<String, CodegenError> {
        Self::emit_c_internal_with_caps(program, true, None, Capabilities::all())
    }

    pub fn emit_native_c_spanned(
        program: &Program,
        spans: Option<&[SpanNode]>,
    ) -> Result<String, CodegenError> {
        Self::emit_c_internal_with_caps(program, true, spans, Capabilities::all())
    }

    pub fn emit_native_c_with_caps(
        program: &Program,
        spans: Option<&[SpanNode]>,
        caps: Capabilities,
    ) -> Result<String, CodegenError> {
        Self::emit_c_internal_with_caps(program, true, spans, caps)
    }

    pub fn emit_native_c_with_caps_timed(
        program: &Program,
        spans: Option<&[SpanNode]>,
        caps: Capabilities,
    ) -> Result<(String, EmitPhaseTimings), CodegenError> {
        Self::emit_c_internal_with_caps_timed(program, true, spans, caps)
    }

    pub fn emit_thin_c(program: &Program) -> Result<String, CodegenError> {
        Self::emit_c_internal_with_caps(program, false, None, Capabilities::all())
    }

    pub fn emit_thin_c_spanned(
        program: &Program,
        spans: Option<&[SpanNode]>,
    ) -> Result<String, CodegenError> {
        Self::emit_c_internal_with_caps(program, false, spans, Capabilities::all())
    }

    pub fn emit_thin_c_with_caps(
        program: &Program,
        spans: Option<&[SpanNode]>,
        caps: Capabilities,
    ) -> Result<String, CodegenError> {
        Self::emit_c_internal_with_caps(program, false, spans, caps)
    }

    pub fn emit_thin_c_with_caps_timed(
        program: &Program,
        spans: Option<&[SpanNode]>,
        caps: Capabilities,
    ) -> Result<(String, EmitPhaseTimings), CodegenError> {
        Self::emit_c_internal_with_caps_timed(program, false, spans, caps)
    }

    fn opcode_required_cap(op: &Opcode) -> Option<&'static str> {
        match op {
            Opcode::Socket
            | Opcode::Bind
            | Opcode::Listen
            | Opcode::Accept
            | Opcode::Write
            | Opcode::Read
            | Opcode::Close
            | Opcode::ReadReq
            | Opcode::ReqMethod
            | Opcode::ReqPath
            | Opcode::ReqBody
            | Opcode::Resp
            | Opcode::RespHeader
            | Opcode::Serve
            | Opcode::ServeTLS
            | Opcode::Route
            | Opcode::Param
            | Opcode::ReqQuery
            | Opcode::ReqHeader
            | Opcode::ReqId
            | Opcode::HttpHeader
            | Opcode::Http
            | Opcode::HttpStatus
            | Opcode::WSConnect
            | Opcode::WSSend
            | Opcode::WSRecv
            | Opcode::WSPoll
            | Opcode::WSEof
            | Opcode::WSClose => Some("net"),
            Opcode::RespFile => Some("fs"),
            Opcode::SQL | Opcode::SQLExec | Opcode::SQLId => Some("sqlite"),
            Opcode::GPUInfo
            | Opcode::GPUAvailable
            | Opcode::GPUAdd
            | Opcode::GPUMul
            | Opcode::GPUDot
            | Opcode::GPUMatMul
            | Opcode::GPUKernel => Some("gpu"),
            Opcode::Exec | Opcode::Sh => Some("sh"),
            Opcode::KVSet
            | Opcode::KVGet
            | Opcode::FileWrite
            | Opcode::FileRead
            | Opcode::FileAppend
            | Opcode::FileExists
            | Opcode::Mkdir
            | Opcode::DirList
            | Opcode::Import => Some("fs"),
            Opcode::FFIOpen
            | Opcode::FFISym
            | Opcode::FFICall0
            | Opcode::FFICall1
            | Opcode::FFICall2
            | Opcode::FFIClose
            | Opcode::SdlOpen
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
            | Opcode::SdlKeyDown => Some("ffi"),
            _ => None,
        }
    }

    fn validate_expr_caps(
        expr: &Expr,
        caps: &Capabilities,
        depth: usize,
    ) -> Result<(), CodegenError> {
        if depth > MAX_CODEGEN_DEPTH {
            return Err(CodegenError::CompileError(
                "Nesting depth exceeds compiler limit".to_string(),
            ));
        }
        match expr {
            Expr::Atom(op) => {
                if let Some(cap) = Self::opcode_required_cap(op) {
                    let allowed = match cap {
                        "net" => caps.net,
                        "sqlite" => caps.sqlite,
                        "gpu" => caps.gpu,
                        "sh" => caps.sh,
                        "fs" => caps.fs,
                        "ffi" => caps.ffi,
                        _ => true,
                    };
                    if !allowed {
                        return Err(CodegenError::CompileError(format!(
                            "Capability '{}' is disabled by --cap (required for {:?})",
                            cap, op
                        )));
                    }
                }
            }
            Expr::List(items) => {
                for item in items {
                    Self::validate_expr_caps(item, caps, depth + 1)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub fn validate_capabilities(
        program: &Program,
        caps: &Capabilities,
    ) -> Result<(), CodegenError> {
        for expr in &program.exprs {
            Self::validate_expr_caps(expr, caps, 0)?;
        }
        Ok(())
    }

    fn has_ui_widgets_expr(expr: &Expr, depth: usize) -> bool {
        if depth > MAX_CODEGEN_DEPTH {
            return false;
        }
        if let Expr::List(list) = expr {
            if let Some(first) = list.first() {
                if matches!(
                    first,
                    Expr::Atom(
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
                            | Opcode::UIChecked
                    )
                ) {
                    return true;
                }
                if *first == Expr::Atom(Opcode::Win) && list.len() > 4 {
                    return true;
                }
            }
            for item in list {
                if Self::has_ui_widgets_expr(item, depth + 1) {
                    return true;
                }
            }
        }
        false
    }

    fn emit_c_internal_with_caps(
        program: &Program,
        standalone: bool,
        spans: Option<&[SpanNode]>,
        caps: Capabilities,
    ) -> Result<String, CodegenError> {
        Self::emit_c_internal_with_metrics(program, standalone, spans, caps, None)
            .map(|(source, _)| source)
    }

    fn emit_c_internal_with_caps_timed(
        program: &Program,
        standalone: bool,
        spans: Option<&[SpanNode]>,
        caps: Capabilities,
    ) -> Result<(String, EmitPhaseTimings), CodegenError> {
        let mut timings = EmitPhaseTimings::default();
        let source = Self::emit_c_internal_with_metrics(
            program,
            standalone,
            spans,
            caps,
            Some(&mut timings),
        )?
        .0;
        timings.generated_c_bytes = source.len();
        Ok((source, timings))
    }

    fn emit_c_internal_with_metrics(
        program: &Program,
        standalone: bool,
        spans: Option<&[SpanNode]>,
        caps: Capabilities,
        mut phase_timings: Option<&mut EmitPhaseTimings>,
    ) -> Result<(String, EmitPhaseTimings), CodegenError> {
        let analysis_started = phase_timings.as_ref().map(|_| Instant::now());
        Self::validate_capabilities(program, &caps)?;
        let mut out = String::new();
        if !caps.net {
            out.push_str("#define LLIR_NO_NET 1\n");
        }
        if !caps.sqlite {
            out.push_str("#define LLIR_NO_SQLITE 1\n");
        }
        if !caps.gpu {
            out.push_str("#define LLIR_NO_GPU 1\n");
        }
        if !caps.sh {
            out.push_str("#define LLIR_NO_SH 1\n");
        }
        if !caps.fs {
            out.push_str("#define LLIR_NO_FS 1\n");
        }
        let structs = Self::collect_struct_declarations(program)?;
        if standalone {
            out.push_str("#define _POSIX_C_SOURCE 200809L\n");
            out.push_str("#define _WIN32_WINNT 0x0601\n");
            out.push_str("#define LLIR_OS_RUNTIME 1\n");
            out.push_str("#define LLIR_RT_EXPORT 1\n");
            let standalone_prelude =
                RT_PRELUDE_H.replace("#include \"../runtime_fwd.h\"", RUNTIME_FWD_H);
            out.push_str(&standalone_prelude);
            out.push('\n');
            for (_, mod_src) in RUNTIME_MODULES {
                let body = mod_src
                    .strip_prefix("#include \"rt_prelude.h\"\r\n")
                    .or_else(|| mod_src.strip_prefix("#include \"rt_prelude.h\"\n"))
                    .unwrap_or(mod_src);
                out.push_str(body);
                out.push('\n');
            }
            out.push('\n');
        } else {
            out.push_str(RUNTIME_FWD_H);
            out.push_str("\n\n");
        }

        let has_ui = program
            .exprs
            .iter()
            .any(|e| Self::has_ui_widgets_expr(e, 0));

        if let (Some(timings), Some(started)) = (phase_timings.as_mut(), analysis_started) {
            timings.codegen_setup_ns = started.elapsed().as_nanos();
        }
        let type_inference_started = phase_timings.as_ref().map(|_| Instant::now());
        // 1. Collect all Fn definitions cleanly & run iterative type inference
        struct RawFn<'a> {
            name: String,
            params: Vec<(String, Option<ValType>)>,
            return_type: Option<ValType>,
            body: &'a [Expr],
            span_node: Option<&'a SpanNode>,
        }
        let mut raw_fns: Vec<RawFn> = Vec::new();
        let mut fn_names_seen: HashSet<String> = HashSet::new();

        for (stmt_idx, expr) in program.exprs.iter().enumerate() {
            let sp_node = spans.and_then(|s| s.get(stmt_idx));
            let sp = sp_node.map(|n| n.span());
            if let Expr::List(list) = expr {
                if !list.is_empty() && list[0] == Expr::Atom(Opcode::Fn) {
                    let FnHeader {
                        name: fn_name,
                        params,
                        return_type,
                        body,
                    } = Self::parse_fn_header(list, &structs).map_err(|e| {
                        attach_error_loc(e, sp, &format!("statement #{}", stmt_idx + 1))
                    })?;
                    if !fn_names_seen.insert(fn_name.clone()) {
                        return Err(attach_error_loc(
                            CodegenError::CompileError(format!(
                                "Duplicate function definition: '{}'",
                                fn_name
                            )),
                            sp,
                            &format!("statement #{}", stmt_idx + 1),
                        ));
                    }
                    raw_fns.push(RawFn {
                        name: fn_name,
                        params,
                        return_type,
                        body,
                        span_node: sp_node,
                    });
                }
            }
        }

        let mut used_as_val = HashSet::new();
        for expr in &program.exprs {
            Self::scan_fn_used_as_value(expr, &mut used_as_val, true, 0);
        }

        let mut fn_sigs: HashMap<String, FnSig> = HashMap::new();
        for f in &raw_fns {
            fn_sigs.insert(
                f.name.clone(),
                FnSig {
                    params: f
                        .params
                        .iter()
                        .map(|(n, opt)| (n.clone(), opt.unwrap_or(ValType::Int)))
                        .collect(),
                    ret_type: f.return_type.unwrap_or(ValType::Int),
                },
            );
        }

        // Allow type information to travel through forwarding chains.
        let inference_passes = (raw_fns.len() + 6).min(256);
        let mut inference_converged = false;
        for _ in 0..inference_passes {
            let mut call_hints: HashMap<(String, usize), ValType> = HashMap::new();
            let mut main_probe_scope: HashMap<String, ValType> = HashMap::new();
            main_probe_scope.insert("last".to_string(), ValType::Int);
            main_probe_scope.insert("client".to_string(), ValType::Int);
            let mut main_probe_locals: HashMap<String, ValType> = HashMap::new();
            for expr in &program.exprs {
                if let Expr::List(list) = expr {
                    if !list.is_empty() && list[0] == Expr::Atom(Opcode::Fn) {
                        continue;
                    }
                }
                let _ = Self::collect_locals(
                    expr,
                    &fn_sigs,
                    &structs,
                    &mut main_probe_scope,
                    &mut main_probe_locals,
                    0,
                );
            }
            for expr in &program.exprs {
                Self::scan_call_site_arg_hints(
                    expr,
                    &fn_sigs,
                    &structs,
                    &main_probe_scope,
                    &mut call_hints,
                    0,
                );
            }

            let mut changed = false;
            let mut next_sigs = fn_sigs.clone();
            for f in &raw_fns {
                let pnames: HashSet<String> = f.params.iter().map(|(n, _)| n.clone()).collect();
                let mut hints: HashMap<String, ValType> = HashMap::new();
                for b in f.body {
                    Self::scan_fn_body_param_hints(b, &pnames, &fn_sigs, &mut hints, 0);
                }

                let mut new_params = Vec::new();
                for (idx, (pname, explicit)) in f.params.iter().enumerate() {
                    let ty = if let Some(t) = explicit {
                        *t
                    } else if let Some(ct) = call_hints.get(&(f.name.clone(), idx)) {
                        if let Some(bt) = hints.get(pname) {
                            merge_val_types(Some(*ct), *bt)
                        } else {
                            *ct
                        }
                    } else if let Some(bt) = hints.get(pname) {
                        *bt
                    } else {
                        ValType::Int
                    };
                    new_params.push((pname.clone(), ty));
                }

                let mut fscope: HashMap<String, ValType> = HashMap::new();
                for (mn, mt) in &main_probe_locals {
                    if !pnames.contains(mn) {
                        fscope.insert(mn.clone(), *mt);
                    }
                }
                for (pn, pt) in &new_params {
                    fscope.insert(pn.clone(), *pt);
                }
                let mut flocals = HashMap::new();
                for b in f.body {
                    let _ =
                        Self::collect_locals(b, &fn_sigs, &structs, &mut fscope, &mut flocals, 0);
                }

                let mut ret_acc: Option<ValType> = None;
                for b in f.body {
                    let _ =
                        Self::scan_fn_ret_types(b, &fn_sigs, &structs, &fscope, &mut ret_acc, 0);
                }
                let new_ret = if let Some(explicit) = f.return_type {
                    explicit
                } else {
                    match ret_acc {
                        Some(t) if t != ValType::Void => t,
                        _ if used_as_val.contains(&f.name) => ValType::Int,
                        Some(ValType::Void) => ValType::Void,
                        None => ValType::Void,
                        _ => ValType::Int,
                    }
                };

                if let Some(prev) = next_sigs.get(&f.name) {
                    if prev.params != new_params || prev.ret_type != new_ret {
                        changed = true;
                    }
                }
                next_sigs.insert(
                    f.name.clone(),
                    FnSig {
                        params: new_params,
                        ret_type: new_ret,
                    },
                );
            }
            fn_sigs = next_sigs;
            if !changed {
                inference_converged = true;
                break;
            }
        }
        if !inference_converged {
            return Err(CodegenError::CompileError(
                "Function type inference did not converge; add explicit type annotations"
                    .to_string(),
            ));
        }
        if let (Some(timings), Some(started)) = (phase_timings.as_mut(), type_inference_started) {
            timings.type_inference_ns = started.elapsed().as_nanos();
        }
        let symbol_analysis_started = phase_timings.as_ref().map(|_| Instant::now());

        // 2. Collect global UI state (when UI widgets are present) + Thread workers
        let mut main_scope: HashMap<String, ValType> = HashMap::new();
        main_scope.insert("last".to_string(), ValType::Int);
        main_scope.insert("client".to_string(), ValType::Int);
        let mut main_locals: HashMap<String, ValType> = HashMap::new();
        for _ in 0..2 {
            for (stmt_idx, expr) in program.exprs.iter().enumerate() {
                if let Expr::List(list) = expr {
                    if !list.is_empty() && list[0] == Expr::Atom(Opcode::Fn) {
                        continue;
                    }
                }
                let sp = spans.and_then(|s| s.get(stmt_idx)).map(|n| n.span());
                Self::collect_locals(
                    expr,
                    &fn_sigs,
                    &structs,
                    &mut main_scope,
                    &mut main_locals,
                    0,
                )
                .map_err(|e| attach_error_loc(e, sp, &format!("statement #{}", stmt_idx + 1)))?;
            }
        }

        let mut thread_bodies: Vec<Vec<Expr>> = Vec::new();
        for expr in &program.exprs {
            Self::validate_worker_launch_context(expr, false, false, false, 0)?;
        }
        for function in &raw_fns {
            for item in function.body {
                Self::validate_worker_launch_context(item, true, false, false, 0)?;
            }
        }
        for expr in &program.exprs {
            Self::collect_threads(expr, &mut thread_bodies, 0)?;
        }

        let mut serve_workers: Vec<ServeWorkerItem> = Vec::new();
        for expr in &program.exprs {
            Self::collect_serves(expr, &mut serve_workers, 0)?;
        }
        let has_serve = !serve_workers.is_empty();

        let mut ui_cbs: Vec<UiCbItem> = Vec::new();
        for expr in &program.exprs {
            Self::collect_ui_cbs(expr, &mut ui_cbs, 0)?;
        }

        let mut promoted_globals: HashSet<String> = HashSet::new();
        if has_ui || has_serve || !thread_bodies.is_empty() {
            for k in main_locals.keys() {
                if k != "last" && k != "client" {
                    promoted_globals.insert(k.clone());
                }
            }
        } else {
            for f in &raw_fns {
                let pnames: HashSet<String> = f.params.iter().map(|(n, _)| n.clone()).collect();
                let mut refs = HashSet::new();
                for b in f.body {
                    Self::collect_referenced_idents(b, &mut refs, 0);
                }
                for r in refs {
                    if main_locals.contains_key(&r) && !pnames.contains(&r) {
                        promoted_globals.insert(r);
                    }
                }
            }
        }
        let promoted_struct_globals: HashSet<String> = promoted_globals
            .iter()
            .filter(|name| matches!(main_locals.get(*name), Some(ValType::Struct(_))))
            .cloned()
            .collect();
        for function in &raw_fns {
            for (param_name, _) in &function.params {
                if promoted_struct_globals.contains(param_name) {
                    return Err(CodegenError::CompileError(format!(
                        "Fn parameter '{}' cannot shadow a promoted global Struct",
                        param_name
                    )));
                }
            }
            for item in function.body {
                Self::validate_try_struct_shadowing(item, &promoted_struct_globals, 0)?;
            }
        }

        if let (Some(timings), Some(started)) = (phase_timings.as_mut(), analysis_started) {
            timings.analysis_ns = started.elapsed().as_nanos();
        }
        if let (Some(timings), Some(started)) = (phase_timings.as_mut(), symbol_analysis_started) {
            timings.symbol_analysis_ns = started.elapsed().as_nanos();
        }
        let lower_emit_started = phase_timings.as_ref().map(|_| Instant::now());

        let mut top_level = String::new();

        // Emit shared file-scope globals (UI state and top-level vars read by Fn)
        if !promoted_globals.is_empty() {
            let mut sorted_names: Vec<String> = promoted_globals.iter().cloned().collect();
            sorted_names.sort();
            for vname in &sorted_names {
                if let Some(&vty) = main_locals.get(vname) {
                    top_level.push_str(&Self::emit_static_global_decl(vname, vty));
                }
            }
            top_level.push('\n');
        }
        if !promoted_struct_globals.is_empty() && (!thread_bodies.is_empty() || has_serve) {
            let mut sorted_names: Vec<String> = promoted_struct_globals.iter().cloned().collect();
            sorted_names.sort();
            top_level.push_str("static void llir_freeze_promoted_structs(void) {\n");
            for name in sorted_names {
                top_level.push_str(&format!("    llir_struct_freeze({});\n", c_var_name(&name)));
            }
            top_level.push_str("}\n\n");
        }

        // Emit forward prototypes for all Fn definitions
        for f in &raw_fns {
            let sig = &fn_sigs[&f.name];
            let params_str = if sig.params.is_empty() {
                "void".to_string()
            } else {
                sig.params
                    .iter()
                    .map(|(n, ty)| format!("{} {}", ty.c_type(), c_var_name(n)))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            top_level.push_str(&format!(
                "static {} {}({});\n",
                sig.ret_type.c_type(),
                c_fn_name(&f.name),
                params_str
            ));
        }
        if !raw_fns.is_empty() {
            top_level.push('\n');
        }

        // Emit UI callback forward declarations
        for cb in &ui_cbs {
            top_level.push_str(&format!(
                "static void llir_ui_cb_{}(int llir_wid);\n",
                cb.id
            ));
        }
        if !ui_cbs.is_empty() {
            top_level.push('\n');
        }

        // Emit concurrent Serve worker forward declarations
        for sw in &serve_workers {
            if sw.is_tls {
                top_level.push_str(&format!(
                    "static void* g_llir_tls_srv_ctx_{} = NULL;\n",
                    sw.id
                ));
            }
            top_level.push_str(&format!(
                "static void llir_serve_worker_{}(int llir_req_sock);\n",
                sw.id
            ));
        }
        if !serve_workers.is_empty() {
            top_level.push('\n');
        }

        // 3. Emit Fn bodies
        let mut global_thread_idx = 0usize;
        let mut global_ui_cb_idx = 0usize;
        let mut global_serve_idx = 0usize;
        let mut global_loop_idx = 0usize;
        let empty_fast_ids: HashSet<usize> = HashSet::new();
        let fn_bodies: HashMap<String, &[Expr]> =
            raw_fns.iter().map(|f| (f.name.clone(), f.body)).collect();
        let mut serve_fast_ids: HashSet<usize> = HashSet::new();

        for f in &raw_fns {
            let sig = fn_sigs.get(&f.name).unwrap().clone();
            let mut scope: HashMap<String, ValType> = HashMap::new();
            for gname in &promoted_globals {
                if let Some(&gty) = main_locals.get(gname) {
                    if !sig.params.iter().any(|(pn, _)| pn == gname) {
                        scope.insert(gname.clone(), gty);
                    }
                }
            }
            let mut param_decls = Vec::new();
            for (pname, pty) in &sig.params {
                scope.insert(pname.clone(), *pty);
                param_decls.push(format!("{} {}", pty.c_type(), c_var_name(pname)));
            }
            let params_str = if param_decls.is_empty() {
                "void".to_string()
            } else {
                param_decls.join(", ")
            };

            let mut fn_locals: HashMap<String, ValType> = HashMap::new();
            for _ in 0..2 {
                for (b_idx, item) in f.body.iter().enumerate() {
                    let sp = f
                        .span_node
                        .and_then(|n| n.child(3 + b_idx).or(Some(n)))
                        .map(|n| n.span());
                    Self::collect_locals(item, &fn_sigs, &structs, &mut scope, &mut fn_locals, 0)
                        .map_err(|e| attach_error_loc(e, sp, &format!("Fn '{}'", f.name)))?;
                }
            }

            let mut fn_body = String::new();
            // Incoming strings are borrowed. A Set may give the parameter an owned replacement.
            for (pname, pty) in &sig.params {
                if *pty == ValType::Str {
                    let owner = c_own_name(pname);
                    fn_body.push_str(&format!("    char* {owner} = NULL;\n    (void){owner};\n"));
                }
            }
            let mut sorted_fn_locals: Vec<String> = fn_locals.keys().cloned().collect();
            sorted_fn_locals.sort();
            for vname in &sorted_fn_locals {
                if !sig.params.iter().any(|(pn, _)| pn == vname) {
                    fn_body.push_str(&Self::emit_local_decl(vname, fn_locals[vname], 4));
                }
            }
            {
                let mut ctx = LoweringCtx {
                    fn_sigs: &fn_sigs,
                    structs: &structs,
                    promoted_globals: &promoted_globals,
                    promoted_struct_globals: &promoted_struct_globals,
                    scope: &mut scope,
                    thread_idx: &mut global_thread_idx,
                    ui_cb_idx: &mut global_ui_cb_idx,
                    serve_idx: &mut global_serve_idx,
                    loop_idx: &mut global_loop_idx,
                    loop_depth: 0,
                    loop_arena_active: false,
                    enclosing_body: None,
                    standalone,
                    allow_scratch_reset: false,
                    in_main: false,
                    has_curr_req: false,
                    workers_started: false,
                    serve_done_label: None,
                    in_route: false,
                    fn_ret_type: Some(sig.ret_type),
                    fast_path_fn_bodies: None,
                    serve_fast_ids: &empty_fast_ids,
                };
                for (b_idx, item) in f.body.iter().enumerate() {
                    let sp = f
                        .span_node
                        .and_then(|n| n.child(3 + b_idx).or(Some(n)))
                        .map(|n| n.span());
                    fn_body.push_str(
                        &Self::lower_stmt(item, &mut ctx, 4, 0)
                            .map_err(|e| attach_error_loc(e, sp, &format!("Fn '{}'", f.name)))?,
                    );
                }
            }
            let default_ret = match sig.ret_type {
                ValType::Void => String::new(),
                ValType::Int => "    return 0;\n".to_string(),
                ValType::Flt => "    return 0.0;\n".to_string(),
                ValType::Str => "    return \"\";\n".to_string(),
                ValType::Dyn => "    return llir_val_nil();\n".to_string(),
                ValType::Result => "    return llir_val_nil();\n".to_string(),
                ValType::Arr
                | ValType::Vec
                | ValType::DynVec
                | ValType::Map
                | ValType::DynMap
                | ValType::Struct(_) => "    return NULL;\n".to_string(),
            };
            top_level.push_str(&format!(
                "static {} {}({}) {{\n{}{}}}\n\n",
                sig.ret_type.c_type(),
                c_fn_name(&f.name),
                params_str,
                fn_body,
                default_ret
            ));
        }

        // Emit UI button/control callbacks
        for cb in &ui_cbs {
            let mut cb_scope = if has_ui {
                main_scope.clone()
            } else {
                HashMap::new()
            };
            let mut cb_locals: HashMap<String, ValType> = HashMap::new();
            for _ in 0..2 {
                for item in &cb.body {
                    Self::collect_locals(
                        item,
                        &fn_sigs,
                        &structs,
                        &mut cb_scope,
                        &mut cb_locals,
                        0,
                    )?;
                }
            }
            let mut cb_body = String::from("    (void)llir_wid;\n");
            let mut sorted_cb_locals: Vec<String> = cb_locals.keys().cloned().collect();
            sorted_cb_locals.sort();
            for vname in &sorted_cb_locals {
                if !has_ui || !main_locals.contains_key(vname) {
                    cb_body.push_str(&Self::emit_local_decl(vname, cb_locals[vname], 4));
                }
            }
            let _ = cb.has_widget_arg;
            let mut nested_cb_dummy = cb.id;
            let mut ctx = LoweringCtx {
                fn_sigs: &fn_sigs,
                structs: &structs,
                promoted_globals: &promoted_globals,
                promoted_struct_globals: &promoted_struct_globals,
                scope: &mut cb_scope,
                thread_idx: &mut global_thread_idx,
                ui_cb_idx: &mut nested_cb_dummy,
                serve_idx: &mut global_serve_idx,
                loop_idx: &mut global_loop_idx,
                loop_depth: 0,
                loop_arena_active: false,
                enclosing_body: None,
                standalone,
                allow_scratch_reset: false,
                in_main: false,
                has_curr_req: false,
                workers_started: false,
                serve_done_label: None,
                in_route: false,
                fn_ret_type: Some(ValType::Void),
                fast_path_fn_bodies: None,
                serve_fast_ids: &empty_fast_ids,
            };
            for item in &cb.body {
                cb_body.push_str(&Self::lower_stmt(item, &mut ctx, 4, 0)?);
            }
            top_level.push_str(&format!(
                "static void llir_ui_cb_{}(int llir_wid) {{\n{}}}\n\n",
                cb.id, cb_body
            ));
        }

        // Emit Thread workers
        let has_threads = !thread_bodies.is_empty();
        for (idx, body) in thread_bodies.iter().enumerate() {
            let tid = idx + 1;
            let mut t_scope = main_scope.clone();
            let mut t_locals: HashMap<String, ValType> = HashMap::new();
            for _ in 0..2 {
                for item in body {
                    Self::collect_locals(item, &fn_sigs, &structs, &mut t_scope, &mut t_locals, 0)?;
                }
            }
            let mut body_code = String::new();
            body_code.push_str("    int llir_v_last = -1;\n");
            body_code.push_str("    int llir_v_client = -1;\n");
            body_code.push_str("    LlirHttpRequest* llir_curr_req = NULL;\n");
            body_code
                .push_str("    (void)llir_v_last; (void)llir_v_client; (void)llir_curr_req;\n");
            let mut sorted_t_locals: Vec<String> = t_locals.keys().cloned().collect();
            sorted_t_locals.sort();
            for vname in &sorted_t_locals {
                if vname != "last" && vname != "client" {
                    body_code.push_str(&Self::emit_local_decl(vname, t_locals[vname], 4));
                }
            }
            let mut t_tid_cursor = 0;
            let mut ctx = LoweringCtx {
                fn_sigs: &fn_sigs,
                structs: &structs,
                promoted_globals: &promoted_globals,
                promoted_struct_globals: &promoted_struct_globals,
                scope: &mut t_scope,
                thread_idx: &mut t_tid_cursor,
                ui_cb_idx: &mut global_ui_cb_idx,
                serve_idx: &mut global_serve_idx,
                loop_idx: &mut global_loop_idx,
                loop_depth: 0,
                loop_arena_active: false,
                enclosing_body: None,
                standalone,
                allow_scratch_reset: false,
                in_main: false,
                has_curr_req: true,
                workers_started: true,
                serve_done_label: None,
                in_route: false,
                fn_ret_type: Some(ValType::Void),
                fast_path_fn_bodies: None,
                serve_fast_ids: &empty_fast_ids,
            };
            for item in body {
                body_code.push_str(&Self::lower_stmt(item, &mut ctx, 4, 0)?);
            }
            top_level.push_str(&format!(
                "static void llir_thread_{}(void) {{\n{}}}\n\n",
                tid, body_code
            ));
        }

        // Emit concurrent Serve HTTP worker handlers
        if !serve_workers.is_empty() {
            top_level.push_str(
                "static inline const char* llir_rt_seg_scan(const char* s, size_t* out_len) {\n\
                 \x20   const char* p = s;\n\
                 \x20   while (*p != '\\0' && *p != '/') p++;\n\
                 \x20   *out_len = (size_t)(p - s);\n\
                 \x20   return (*p == '/') ? p : NULL;\n\
                 }\n\
                 static inline int llir_rt_memeq(const char* a, const char* b, size_t n) {\n\
                 \x20   for (size_t i = 0; i < n; i++) { if (a[i] != b[i]) return 0; }\n\
                 \x20   return 1;\n\
                 }\n\
                 static inline int llir_rt_streq(const char* a, const char* b) {\n\
                 \x20   while (*a && *a == *b) { a++; b++; }\n\
                 \x20   return *a == *b;\n\
                 }\n\n",
            );
        }
        for sw in &serve_workers {
            let mut srv_scope = main_scope.clone();
            let mut srv_locals: HashMap<String, ValType> = HashMap::new();
            for _ in 0..2 {
                for item in &sw.body {
                    if let Expr::List(rl) = item {
                        if !rl.is_empty() && rl[0] == Expr::Atom(Opcode::Route) {
                            continue;
                        }
                    }
                    Self::collect_locals(
                        item,
                        &fn_sigs,
                        &structs,
                        &mut srv_scope,
                        &mut srv_locals,
                        0,
                    )?;
                }
            }
            let done_lbl = format!("llir_req_done_{}", sw.id);
            let mut srv_body = String::new();
            if sw.is_tls {
                srv_body.push_str(&format!(
                    "    if (!llir_tls_ev_active() && !llir_tls_srv_accept(g_llir_tls_srv_ctx_{}, llir_req_sock)) {{ llir_sock_close(llir_req_sock); return; }}\n",
                    sw.id
                ));
            }
            srv_body.push_str("    LlirConnBuf llir_cbuf = {0};\n");
            srv_body.push_str("    int llir_ev_mode = llir_tls_ev_active();\n");
            srv_body
                .push_str("    for (int llir_ka_iter = 0; llir_ka_iter < 64; llir_ka_iter++) {\n");
            // Event-mode workers run inside llir_ev_run_worker_item's request
            // arena and scratch lifetime; only legacy workers own this scope.
            srv_body.push_str("        if (!llir_ev_mode) llir_req_arena_enter();\n");
            srv_body.push_str("        int llir_v_last = -1;\n");
            srv_body.push_str("        int llir_v_client = llir_req_sock;\n");
            srv_body.push_str("        LlirHttpRequest* llir_curr_req = llir_ev_mode ? llir_tls_ev_get_req() : llir_sock_read_req_ka(llir_req_sock, &llir_cbuf);\n");
            srv_body.push_str("        (void)llir_v_last; (void)llir_v_client;\n");
            srv_body.push_str("        if (!llir_curr_req) { if (!llir_ev_mode) { llir_req_arena_leave(); llir_scratch_reset(); } break; }\n");
            srv_body.push_str("        int llir_keep = llir_ev_mode ? llir_tls_ev_get_keep_alive() : ((llir_curr_req->valid && llir_cbuf.keep_alive && llir_ka_iter < 63) ? 1 : 0);\n");
            srv_body.push_str("        llir_tls_set_keep_alive(llir_keep);\n");
            srv_body.push_str("        llir_tls_set_req(llir_curr_req, llir_req_sock);\n");
            srv_body.push_str("        int llir_handled = 0;\n");
            srv_body.push_str(&format!("        if (0) goto {};\n", done_lbl));

            let mut sorted_srv_locals: Vec<String> = srv_locals.keys().cloned().collect();
            sorted_srv_locals.sort();
            for vname in &sorted_srv_locals {
                if vname != "last" && vname != "client" && !main_locals.contains_key(vname) {
                    srv_body.push_str(&Self::emit_local_decl(vname, srv_locals[vname], 8));
                }
            }

            srv_body.push_str("        if (llir_curr_req->valid) {\n");
            let mut srv_thread_idx = 0usize;
            let mut srv_cb_idx = 0usize;
            let mut srv_nested_idx = sw.id;
            {
                let mut ctx = LoweringCtx {
                    fn_sigs: &fn_sigs,
                    structs: &structs,
                    promoted_globals: &promoted_globals,
                    promoted_struct_globals: &promoted_struct_globals,
                    scope: &mut srv_scope,
                    thread_idx: &mut srv_thread_idx,
                    ui_cb_idx: &mut srv_cb_idx,
                    serve_idx: &mut srv_nested_idx,
                    loop_idx: &mut global_loop_idx,
                    loop_depth: 0,
                    loop_arena_active: false,
                    enclosing_body: None,
                    standalone,
                    allow_scratch_reset: true,
                    in_main: false,
                    has_curr_req: true,
                    workers_started: true,
                    serve_done_label: Some(done_lbl.clone()),
                    in_route: false,
                    fn_ret_type: Some(ValType::Void),
                    fast_path_fn_bodies: None,
                    serve_fast_ids: &empty_fast_ids,
                };
                Self::lower_serve_body_with_route_trie(&sw.body, &mut ctx, 12, &mut srv_body)?;
            }
            srv_body.push_str("        } else {\n");
            srv_body.push_str("            llir_tls_set_keep_alive(0);\n");
            srv_body.push_str("            llir_sock_resp(llir_req_sock, 400, \"text/plain\", \"Bad Request\");\n");
            srv_body.push_str("            llir_handled = 1;\n");
            srv_body.push_str("            llir_keep = 0;\n");
            srv_body.push_str("        }\n");
            srv_body.push_str(&format!("        {}:;\n", done_lbl));
            srv_body.push_str("        if (!llir_handled && llir_tls_get_sock() >= 0) {\n");
            srv_body.push_str("            llir_sock_resp(llir_tls_get_sock(), 404, \"application/json\", \"{\\\"error\\\":\\\"not found\\\"}\");\n");
            srv_body.push_str("        }\n");
            srv_body.push_str(
                "        if (!llir_ev_mode) { llir_req_arena_leave(); llir_scratch_reset(); }\n",
            );
            srv_body
                .push_str("        if (llir_ev_mode) { llir_tls_set_req(NULL, -1); return; }\n");
            srv_body.push_str("        if (!llir_keep || llir_tls_get_sock() < 0) break;\n");
            srv_body.push_str("    }\n");
            srv_body.push_str("    llir_tls_set_keep_alive(0);\n");
            srv_body.push_str(
                "    if (llir_tls_get_sock() >= 0) llir_sock_close(llir_tls_get_sock());\n",
            );
            srv_body.push_str("    llir_tls_set_req(NULL, -1);\n");

            top_level.push_str(&format!(
                "static void llir_serve_worker_{}(int llir_req_sock) {{\n{}}}\n\n",
                sw.id, srv_body
            ));
            if !sw.is_tls {
                match classify_serve_fast_path(&sw.body, &fn_bodies) {
                    FastPathKind::None => {}
                    FastPathKind::AllInline => {
                        serve_fast_ids.insert(sw.id);
                        top_level.push_str(&format!(
                            "static int llir_serve_fast_{}(int llir_req_sock) {{\n    llir_serve_worker_{}(llir_req_sock);\n    return 1;\n}}\n\n",
                            sw.id, sw.id
                        ));
                    }
                    FastPathKind::Selective => {
                        serve_fast_ids.insert(sw.id);
                        let fast_done_lbl = format!("llir_fast_done_{}", sw.id);
                        let mut fast_scope = main_scope.clone();
                        for (vname, vty) in &srv_locals {
                            fast_scope.entry(vname.clone()).or_insert(*vty);
                        }
                        let mut fast_body = String::new();
                        fast_body.push_str("    int llir_v_last = -1;\n");
                        fast_body.push_str("    int llir_v_client = llir_req_sock;\n");
                        fast_body.push_str(
                            "    LlirHttpRequest* llir_curr_req = llir_tls_ev_get_req();\n",
                        );
                        fast_body.push_str("    (void)llir_v_last; (void)llir_v_client;\n");
                        fast_body.push_str("    if (!llir_curr_req) return 0;\n");
                        fast_body.push_str("    int llir_keep = llir_tls_ev_get_keep_alive();\n");
                        fast_body.push_str("    llir_tls_set_keep_alive(llir_keep);\n");
                        fast_body.push_str("    llir_tls_set_req(llir_curr_req, llir_req_sock);\n");
                        fast_body.push_str("    int llir_handled = 0;\n");
                        fast_body.push_str(&format!("    if (0) goto {};\n", fast_done_lbl));
                        for vname in &sorted_srv_locals {
                            if vname != "last"
                                && vname != "client"
                                && !main_locals.contains_key(vname)
                            {
                                fast_body.push_str(&Self::emit_local_decl(
                                    vname,
                                    srv_locals[vname],
                                    4,
                                ));
                            }
                        }
                        fast_body.push_str("    if (llir_curr_req->valid) {\n");
                        let mut f_thread_idx = 0usize;
                        let mut f_cb_idx = 0usize;
                        let mut f_nested_idx = sw.id;
                        {
                            let mut fctx = LoweringCtx {
                                fn_sigs: &fn_sigs,
                                structs: &structs,
                                promoted_globals: &promoted_globals,
                                promoted_struct_globals: &promoted_struct_globals,
                                scope: &mut fast_scope,
                                thread_idx: &mut f_thread_idx,
                                ui_cb_idx: &mut f_cb_idx,
                                serve_idx: &mut f_nested_idx,
                                loop_idx: &mut global_loop_idx,
                                loop_depth: 0,
                                loop_arena_active: false,
                                enclosing_body: None,
                                standalone,
                                allow_scratch_reset: true,
                                in_main: false,
                                has_curr_req: true,
                                workers_started: true,
                                serve_done_label: Some(fast_done_lbl.clone()),
                                in_route: false,
                                fn_ret_type: Some(ValType::Void),
                                fast_path_fn_bodies: Some(&fn_bodies),
                                serve_fast_ids: &empty_fast_ids,
                            };
                            Self::lower_serve_body_with_route_trie(
                                &sw.body,
                                &mut fctx,
                                8,
                                &mut fast_body,
                            )?;
                        }
                        fast_body.push_str("    } else {\n");
                        fast_body.push_str("        llir_tls_set_keep_alive(0);\n");
                        fast_body.push_str("        llir_sock_resp(llir_req_sock, 400, \"text/plain\", \"Bad Request\");\n");
                        fast_body.push_str("        llir_handled = 1;\n");
                        fast_body.push_str("        llir_keep = 0;\n");
                        fast_body.push_str("    }\n");
                        fast_body.push_str(&format!("    {}:;\n", fast_done_lbl));
                        fast_body
                            .push_str("    if (!llir_handled && llir_tls_get_sock() >= 0) {\n");
                        fast_body.push_str("        llir_sock_resp(llir_tls_get_sock(), 404, \"application/json\", \"{\\\"error\\\":\\\"not found\\\"}\");\n");
                        fast_body.push_str("    }\n");
                        fast_body.push_str("    llir_tls_set_req(NULL, -1);\n");
                        fast_body.push_str("    return 1;\n");
                        top_level.push_str(&format!(
                            "static int llir_serve_fast_{}(int llir_req_sock) {{\n{}}}\n\n",
                            sw.id, fast_body
                        ));
                    }
                }
            }
        }

        out.push_str(&top_level);

        // 4. Emit main()
        out.push_str("int main(int argc, char** argv) {\n");
        out.push_str("    llir_args_set(argc, argv);\n");
        if let Some(ref root) = caps.fs_root {
            let escaped = escape_c_string(root)?;
            out.push_str(&format!("    llir_fs_set_root({});\n", escaped));
        }
        if standalone {
            out.push_str("#ifdef _WIN32\n    WSADATA llir_wsa;\n    WSAStartup(MAKEWORD(2,2), &llir_wsa);\n    atexit((void (*)(void))WSACleanup);\n#endif\n");
        }
        out.push_str("    int llir_v_last = -1;\n");
        out.push_str("    int llir_v_client = -1;\n");
        out.push_str("    LlirHttpRequest* llir_curr_req = NULL;\n");
        out.push_str("    (void)llir_v_last; (void)llir_v_client; (void)llir_curr_req;\n");
        out.push_str("    int llir_ret_code = 0;\n");

        let mut sorted_main_locals: Vec<String> = main_locals.keys().cloned().collect();
        sorted_main_locals.sort();
        for vname in &sorted_main_locals {
            if vname != "last" && vname != "client" && !promoted_globals.contains(vname) {
                out.push_str(&Self::emit_local_decl(vname, main_locals[vname], 4));
            }
        }

        let mut current_thread_idx = 0;
        let mut current_ui_cb_idx = 0;
        let mut current_serve_idx = 0;
        let mut current_loop_idx = 0;
        {
            let mut ctx = LoweringCtx {
                fn_sigs: &fn_sigs,
                structs: &structs,
                promoted_globals: &promoted_globals,
                promoted_struct_globals: &promoted_struct_globals,
                scope: &mut main_scope,
                thread_idx: &mut current_thread_idx,
                ui_cb_idx: &mut current_ui_cb_idx,
                serve_idx: &mut current_serve_idx,
                loop_idx: &mut current_loop_idx,
                loop_depth: 0,
                loop_arena_active: false,
                enclosing_body: Some(&program.exprs),
                standalone,
                allow_scratch_reset: !has_threads,
                in_main: true,
                has_curr_req: true,
                workers_started: false,
                serve_done_label: None,
                in_route: false,
                fn_ret_type: None,
                fast_path_fn_bodies: None,
                serve_fast_ids: &serve_fast_ids,
            };
            for (stmt_idx, expr) in program.exprs.iter().enumerate() {
                if let Expr::List(list) = expr {
                    if !list.is_empty() && list[0] == Expr::Atom(Opcode::Fn) {
                        continue;
                    }
                }
                let sp = spans.and_then(|s| s.get(stmt_idx)).map(|n| n.span());
                out.push_str(&Self::lower_stmt(expr, &mut ctx, 4, 0).map_err(|e| {
                    attach_error_loc(e, sp, &format!("statement #{}", stmt_idx + 1))
                })?);
            }
        }

        out.push_str("    llir_exit_cleanup(llir_v_last, llir_v_client);\n");
        out.push_str("    return llir_ret_code;\n}\n");
        if let (Some(timings), Some(started)) = (phase_timings.as_mut(), lower_emit_started) {
            timings.lower_emit_ns = started.elapsed().as_nanos();
        }
        Ok((
            out,
            phase_timings.map(|timings| *timings).unwrap_or_default(),
        ))
    }

    fn default_return_stmt(fn_ret_type: Option<ValType>, pad: &str) -> String {
        match fn_ret_type {
            Some(ValType::Void) => format!("{}return;\n", pad),
            Some(ValType::Flt) => format!("{}return 0.0;\n", pad),
            Some(ValType::Str) => format!("{}return \"\";\n", pad),
            Some(ValType::Dyn) | Some(ValType::Result) => {
                format!("{}return llir_val_nil();\n", pad)
            }
            Some(
                ValType::Arr
                | ValType::Vec
                | ValType::DynVec
                | ValType::Map
                | ValType::DynMap
                | ValType::Struct(_),
            ) => format!("{}return NULL;\n", pad),
            Some(ValType::Int) | None => format!("{}return 0;\n", pad),
        }
    }

    fn emit_local_decl(name: &str, ty: ValType, indent: usize) -> String {
        let pad = " ".repeat(indent);
        let cname = c_var_name(name);
        match ty {
            ValType::Int => format!("{}int {} = 0;\n", pad, cname),
            ValType::Flt => format!("{}double {} = 0.0;\n", pad, cname),
            ValType::Str => format!(
                "{}const char* {} = \"\";\n{}char* {} = NULL;\n",
                pad,
                cname,
                pad,
                c_own_name(name)
            ),
            ValType::Arr => format!("{}LlirArr* {} = NULL;\n", pad, cname),
            ValType::Vec => format!("{}LlirVec* {} = NULL;\n", pad, cname),
            ValType::DynVec => format!("{}LlirDynVec* {} = NULL;\n", pad, cname),
            ValType::Map => format!("{}LlirMap* {} = NULL;\n", pad, cname),
            ValType::DynMap => format!("{}LlirDynMap* {} = NULL;\n", pad, cname),
            ValType::Struct(_) => format!("{}LlirDynMap* {} = NULL;\n", pad, cname),
            ValType::Dyn => format!(
                "{}LlirVal {} = {{ LLIR_VAL_NIL, 0, 0.0, NULL, NULL, NULL, NULL }};\n",
                pad, cname
            ),
            ValType::Result => format!(
                "{}LlirVal {} = {{ LLIR_VAL_NIL, 0, 0.0, NULL, NULL, NULL, NULL }};\n",
                pad, cname
            ),
            ValType::Void => String::new(),
        }
    }

    fn emit_static_global_decl(name: &str, ty: ValType) -> String {
        let cname = c_var_name(name);
        match ty {
            ValType::Int => format!("static int {} = 0;\n", cname),
            ValType::Flt => format!("static double {} = 0.0;\n", cname),
            ValType::Str => format!(
                "static const char* {} = \"\";\nstatic char* {} = NULL;\n",
                cname,
                c_own_name(name)
            ),
            ValType::Arr => format!("static LlirArr* {} = NULL;\n", cname),
            ValType::Vec => format!("static LlirVec* {} = NULL;\n", cname),
            ValType::DynVec => format!("static LlirDynVec* {} = NULL;\n", cname),
            ValType::Map => format!("static LlirMap* {} = NULL;\n", cname),
            ValType::DynMap => format!("static LlirDynMap* {} = NULL;\n", cname),
            ValType::Struct(_) => format!("static LlirDynMap* {} = NULL;\n", cname),
            ValType::Dyn => format!(
                "static LlirVal {} = {{ LLIR_VAL_NIL, 0, 0.0, NULL, NULL, NULL, NULL }};\n",
                cname
            ),
            ValType::Result => format!(
                "static LlirVal {} = {{ LLIR_VAL_NIL, 0, 0.0, NULL, NULL, NULL, NULL }};\n",
                cname
            ),
            ValType::Void => String::new(),
        }
    }

    fn emit_promoted_struct_freezes(ctx: &LoweringCtx, indent: usize) -> String {
        if ctx.promoted_struct_globals.is_empty() {
            String::new()
        } else {
            format!("{}llir_freeze_promoted_structs();\n", " ".repeat(indent))
        }
    }

    fn validate_worker_launch_context(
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

    fn validate_try_struct_shadowing(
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

    fn collect_threads(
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

    fn collect_serves(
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

    fn collect_ui_cbs(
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

    fn lower_expr(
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
                    Expr::Atom(
                        op @ (Opcode::Trim | Opcode::Lower | Opcode::Upper | Opcode::UrlEnc),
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

    fn lower_file_read(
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

    fn sql_bind_expr(p: &LoweredExpr) -> Result<String, CodegenError> {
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

    fn lower_try_arm(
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
                code.push_str(&Self::lower_stmt(item, ctx, indent + 4, depth + 1)?);
            }
            Ok::<String, CodegenError>(code)
        })();
        *ctx.scope = previous_scope;
        lowered.push_str(&body_result?);
        Ok(lowered)
    }

    fn try_arm_parts<'a>(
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

    fn lower_stmt(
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
                    Expr::Atom(Opcode::Struct) => Ok(String::new()),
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
                            s.push_str(&Self::lower_stmt(item, ctx, indent, depth + 1)?);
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
                        *ctx.loop_idx += 1;
                        let lid = *ctx.loop_idx;
                        let mut s = format!("{}{{\n", pad);
                        let cv = c_var_name(&var_name);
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
                        for item in &list[3..] {
                            s.push_str(&Self::lower_stmt(item, ctx, indent + 8, depth + 1)?);
                        }
                        ctx.loop_depth -= 1;
                        s.push_str(&format!("{}    }}\n{}}}\n", pad, pad));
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
                                s.push_str(&Self::lower_stmt(item, ctx, indent + 4, depth + 1)?);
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
                        s.push_str(&Self::lower_stmt(&list[2], ctx, indent + 4, depth + 1)?);
                        if list.len() == 4 {
                            s.push_str(&format!("{}}} else {{\n", pad));
                            s.push_str(&Self::lower_stmt(&list[3], ctx, indent + 4, depth + 1)?);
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
                        let use_arena = loop_can_use_arena(expr, Some(&list[1]), &list[2..], ctx);
                        let needs_scratch = loop_needs_scratch_reset(Some(&list[1]), &list[2..]);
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
                            s.push_str(&Self::lower_stmt(item, ctx, indent + 4, depth + 1)?);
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
                        let use_arena = loop_can_use_arena(expr, None, &list[4..], ctx);
                        let needs_scratch = loop_needs_scratch_reset(None, &list[4..]);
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
                            s.push_str(&Self::lower_stmt(item, ctx, indent + 8, depth + 1)?);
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
                        let use_arena = loop_can_use_arena(expr, None, &list[1..], ctx);
                        let needs_scratch = loop_needs_scratch_reset(None, &list[1..]);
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
                            s.push_str(&Self::lower_stmt(item, ctx, indent + 4, depth + 1)?);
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
                        if list.len() != 2 {
                            return Err(CodegenError::CompileError(
                                "RespFile expects (RespFile path)".to_string(),
                            ));
                        }
                        let path = Self::lower_expr(&list[1], ctx, depth + 1)?;
                        if path.ty != ValType::Str {
                            return Err(CodegenError::CompileError(
                                "RespFile path must be Str".to_string(),
                            ));
                        }
                        Ok(format!(
                            "{}llir_sock_resp_file(llir_tls_get_sock(), {});\n",
                            pad, path.code
                        ))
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
