use llir_syntax::ast::{Expr, Opcode, Program};
use llir_syntax::lexer::Span;
use llir_syntax::parser::SpanNode;
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

const MAX_CODEGEN_DEPTH: usize = 128;
const MAX_STATIC_ARR_SIZE: i32 = 10_000_000;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
mod c_syntax;
mod caps;
mod lower_expr;
mod lower_ext;
mod lower_stmt;
mod native;
mod route_trie;
mod runtime_cache;
mod runtime_sources;
mod signatures;
mod toolchain;
mod typecheck;
mod worker_collect;
use worker_collect::CodegenFeatures;

use c_syntax::{
    c_fn_name, c_own_name, c_var_name, escape_c_string, format_c_f64, format_c_i32, validate_ident,
    validate_kv_literal,
};
pub use caps::{Capabilities, OptLevel};

use runtime_sources::{select_runtime_modules, RT_PRELUDE_H, RUNTIME_FWD_H};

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

#[derive(Debug, Clone)]
struct EnumVariantInfo {
    name: String,
    tag: i32,
    fields: Vec<ValType>,
}

#[derive(Debug, Clone)]
struct EnumInfo {
    name: String,
    variants: HashMap<String, EnumVariantInfo>,
    variant_order: Vec<String>,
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
    enums: &'a HashMap<String, EnumInfo>,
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
mod android_abi;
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

fn strip_outer_parens(s: &str) -> &str {
    let trimmed = s.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('(') && trimmed.ends_with(')') {
        let bytes = trimmed.as_bytes();
        let mut depth: usize = 0;
        let mut closes_at_end = true;
        for (i, &b) in bytes.iter().enumerate() {
            if b == b'(' {
                depth += 1;
            } else if b == b')' {
                depth = depth.saturating_sub(1);
                if depth == 0 && i + 1 < bytes.len() {
                    closes_at_end = false;
                    break;
                }
            }
        }
        if closes_at_end && depth == 0 {
            return trimmed[1..trimmed.len() - 1].trim();
        }
    }
    trimmed
}

fn expr_to_int_cond(e: &LoweredExpr) -> Result<String, CodegenError> {
    match e.ty {
        ValType::Int => Ok(strip_outer_parens(&e.code).to_string()),
        ValType::Flt => Ok(format!("({}) != 0.0", e.code)),
        ValType::Dyn => Ok(format!("llir_val_to_int({})", e.code)),
        ValType::Str => Ok(format!("({})[0] != '\\0'", e.code)),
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TargetProfile {
    #[default]
    Host,
    Android,
}

impl Compiler {
    pub fn emit_library_c(
        program: &Program,
        spans: Option<&[SpanNode]>,
        caps: Capabilities,
    ) -> Result<(String, String), CodegenError> {
        Self::emit_library_c_with_target(program, spans, caps, TargetProfile::Host)
    }

    pub fn emit_library_c_with_target(
        program: &Program,
        spans: Option<&[SpanNode]>,
        caps: Capabilities,
        target: TargetProfile,
    ) -> Result<(String, String), CodegenError> {
        let (source, _) =
            Self::emit_c_internal_with_metrics(program, true, spans, caps, None, true, target)?;
        let exports = Self::library_export_names(program)?;
        Ok((source, android_abi::emit_abi_header(&exports)))
    }

    fn library_export_names(program: &Program) -> Result<Vec<String>, CodegenError> {
        let mut exports = Vec::new();
        for expr in &program.exprs {
            let Expr::List(list) = expr else { continue };
            if !matches!(list.first(), Some(Expr::Atom(Opcode::Export))) {
                continue;
            }
            let Some(Expr::Ident(name)) = list.get(1) else {
                return Err(CodegenError::CompileError(
                    "Export expects a function identifier".to_string(),
                ));
            };
            exports.push(name.clone());
        }
        Ok(exports)
    }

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

    pub fn emit_native_c_with_target(
        program: &Program,
        spans: Option<&[SpanNode]>,
        caps: Capabilities,
        target: TargetProfile,
    ) -> Result<String, CodegenError> {
        Self::emit_c_internal_with_metrics(program, true, spans, caps, None, false, target)
            .map(|(source, _)| source)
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

    pub fn opcode_required_cap(op: &Opcode) -> Option<&'static str> {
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
            | Opcode::HttpRespHeader
            | Opcode::WSConnect
            | Opcode::WSSend
            | Opcode::WSRecv
            | Opcode::WSPoll
            | Opcode::WSEof
            | Opcode::WSCloseCode
            | Opcode::WSClose => Some("net"),
            Opcode::RespFile => Some("fs"),
            Opcode::SQL
            | Opcode::SQLExec
            | Opcode::SQLId
            | Opcode::SQLTxBegin
            | Opcode::SQLTxExec
            | Opcode::SQLTxQuery
            | Opcode::SQLTxCommit
            | Opcode::SQLTxRollback => Some("sqlite"),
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
            | Opcode::FSumInts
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
            Opcode::Env => Some("env"),
            _ => None,
        }
    }

    fn validate_expr_caps(
        expr: &Expr,
        span_node: Option<&SpanNode>,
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
                        "env" => caps.env,
                        _ => true,
                    };
                    if !allowed {
                        let msg = if let Some(sp) = span_node.map(|n| n.span()) {
                            format!(
                                "{}:{}: Capability '{}' is disabled by --cap (required for {:?})",
                                sp.line, sp.col, cap, op
                            )
                        } else {
                            format!(
                                "Capability '{}' is disabled by --cap (required for {:?})",
                                cap, op
                            )
                        };
                        return Err(CodegenError::CompileError(msg));
                    }
                }
            }
            Expr::List(items) => {
                for (idx, item) in items.iter().enumerate() {
                    let child_span = span_node.and_then(|n| n.child(idx));
                    Self::validate_expr_caps(item, child_span, caps, depth + 1)?;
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
        Self::validate_capabilities_with_spans(program, None, caps)
    }

    pub fn validate_capabilities_with_spans(
        program: &Program,
        spans: Option<&[SpanNode]>,
        caps: &Capabilities,
    ) -> Result<(), CodegenError> {
        for (idx, expr) in program.exprs.iter().enumerate() {
            let sp = spans.and_then(|s| s.get(idx));
            Self::validate_expr_caps(expr, sp, caps, 0)?;
        }
        Ok(())
    }

    fn emit_c_internal_with_caps(
        program: &Program,
        standalone: bool,
        spans: Option<&[SpanNode]>,
        caps: Capabilities,
    ) -> Result<String, CodegenError> {
        Self::emit_c_internal_with_metrics(
            program,
            standalone,
            spans,
            caps,
            None,
            false,
            TargetProfile::Host,
        )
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
            false,
            TargetProfile::Host,
        )?
        .0;
        timings.generated_c_bytes = source.len();
        Ok((source, timings))
    }

    fn emit_c_internal_with_metrics(
        program: &Program,
        standalone: bool,
        spans: Option<&[SpanNode]>,
        mut caps: Capabilities,
        mut phase_timings: Option<&mut EmitPhaseTimings>,
        library_mode: bool,
        target: TargetProfile,
    ) -> Result<(String, EmitPhaseTimings), CodegenError> {
        let analysis_started = phase_timings.as_ref().map(|_| Instant::now());
        if target == TargetProfile::Android {
            caps.gpu = false;
            caps.sh = false;
        }
        Self::validate_capabilities_with_spans(program, spans, &caps)?;
        let mut library_exports = Vec::new();
        let mut export_names_seen = HashSet::new();
        for (stmt_idx, expr) in program.exprs.iter().enumerate() {
            let sp = spans.and_then(|s| s.get(stmt_idx)).map(|n| n.span());
            let is_fn = matches!(expr, Expr::List(list) if matches!(list.first(), Some(Expr::Atom(Opcode::Fn))));
            let export = match expr {
                Expr::List(list) if matches!(list.first(), Some(Expr::Atom(Opcode::Export))) => {
                    Some(list)
                }
                _ => None,
            };
            if let Some(list) = export {
                if !library_mode {
                    return Err(attach_error_loc(
                        CodegenError::CompileError(
                            "Export declarations require --library".to_string(),
                        ),
                        sp,
                        &format!("statement #{}", stmt_idx + 1),
                    ));
                }
                if list.len() != 2 {
                    return Err(attach_error_loc(
                        CodegenError::CompileError(
                            "Export expects exactly one function name".to_string(),
                        ),
                        sp,
                        &format!("statement #{}", stmt_idx + 1),
                    ));
                }
                let Expr::Ident(name) = &list[1] else {
                    return Err(attach_error_loc(
                        CodegenError::CompileError(
                            "Export expects a function identifier".to_string(),
                        ),
                        sp,
                        &format!("statement #{}", stmt_idx + 1),
                    ));
                };
                validate_ident(name).map_err(|e| {
                    attach_error_loc(e, sp, &format!("statement #{}", stmt_idx + 1))
                })?;
                if !export_names_seen.insert(name.clone()) {
                    return Err(attach_error_loc(
                        CodegenError::CompileError(format!(
                            "Duplicate ABI export declaration '{}'",
                            name
                        )),
                        sp,
                        &format!("statement #{}", stmt_idx + 1),
                    ));
                }
                library_exports.push(name.clone());
            } else if library_mode && !is_fn {
                return Err(attach_error_loc(
                    CodegenError::CompileError(
                        "Android library modules reject non-function top-level state".to_string(),
                    ),
                    sp,
                    &format!("statement #{}", stmt_idx + 1),
                ));
            }
        }
        if library_mode && library_exports.is_empty() {
            return Err(CodegenError::CompileError(
                "Android library module must declare at least one Export".to_string(),
            ));
        }
        const RUNTIME_FWD_INCLUDE: &str = "#include \"../runtime_fwd.h\"";
        let selected_modules = select_runtime_modules(target, &caps);
        let runtime_prefix_capacity = if standalone {
            RT_PRELUDE_H
                .len()
                .saturating_sub(RUNTIME_FWD_INCLUDE.len())
                .saturating_add(RUNTIME_FWD_H.len())
                .saturating_add(
                    selected_modules
                        .iter()
                        .map(|(_, source)| source.len().saturating_add(1))
                        .sum::<usize>(),
                )
                .saturating_add(1)
        } else {
            RUNTIME_FWD_H.len().saturating_add(2)
        };
        let mut out = String::with_capacity(runtime_prefix_capacity);
        if target == TargetProfile::Android {
            out.push_str("#define LLIR_ANDROID_PROFILE 1\n");
            out.push_str("#define LLIR_NO_UI 1\n");
        }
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
        let enums = Self::collect_enum_declarations(program)?;
        if standalone {
            out.push_str("#define _POSIX_C_SOURCE 200809L\n");
            out.push_str("#define _WIN32_WINNT 0x0601\n");
            out.push_str("#define LLIR_OS_RUNTIME 1\n");
            out.push_str("#define LLIR_RT_EXPORT 1\n");
            if library_mode {
                out.push_str("#define LLIR_RT_LIBRARY 1\n");
            }
            if let Some(include_offset) = RT_PRELUDE_H.find(RUNTIME_FWD_INCLUDE) {
                out.push_str(&RT_PRELUDE_H[..include_offset]);
                out.push_str(RUNTIME_FWD_H);
                out.push_str(&RT_PRELUDE_H[include_offset + RUNTIME_FWD_INCLUDE.len()..]);
            } else {
                out.push_str(RT_PRELUDE_H);
            }
            out.push('\n');
            for (_, mod_src) in selected_modules {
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

        // Emit strict ISO C11 constructors for tagged-union Enum variants.
        let mut enum_names: Vec<&String> = enums.keys().collect();
        enum_names.sort();
        for ename in enum_names {
            let einfo = &enums[ename];
            for vname in &einfo.variant_order {
                let vinfo = &einfo.variants[vname];
                out.push_str(&format!(
                    "static LlirDynMap* llir_enum_{}_{}(",
                    einfo.name, vinfo.name
                ));
                if vinfo.fields.is_empty() {
                    out.push_str("void");
                } else {
                    for (idx, ty) in vinfo.fields.iter().enumerate() {
                        if idx > 0 {
                            out.push_str(", ");
                        }
                        out.push_str(&format!("{} f{}", ty.c_type(), idx));
                    }
                }
                out.push_str(") {\n    LlirDynMap* _e = llir_dynmap_new();\n");
                out.push_str(&format!(
                    "    llir_dynmap_set(_e, \"__tag\", llir_val_int({}));\n",
                    vinfo.tag
                ));
                for (idx, ty) in vinfo.fields.iter().enumerate() {
                    let wrapped = match ty {
                        ValType::Int => format!("llir_val_int(f{})", idx),
                        ValType::Flt => format!("llir_val_flt(f{})", idx),
                        ValType::Str => format!("llir_val_str(f{})", idx),
                        ValType::DynVec => format!("llir_val_vec(f{})", idx),
                        ValType::DynMap | ValType::Struct(_) => format!("llir_val_map(f{})", idx),
                        ValType::Dyn | ValType::Result => format!("f{}", idx),
                        _ => format!("llir_val_int((int64_t)(f{}))", idx),
                    };
                    out.push_str(&format!(
                        "    llir_dynmap_set(_e, \"{}\", {});\n",
                        idx, wrapped
                    ));
                }
                out.push_str("    return _e;\n}\n");
            }
        }

        let features = CodegenFeatures::scan(&program.exprs);
        let has_ui = features.has_ui;
        let local_analysis_passes = if features.needs_collection_reanalysis {
            2
        } else {
            1
        };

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

        let mut fn_sigs: HashMap<String, FnSig> = HashMap::new();
        if !raw_fns.is_empty() {
            let mut used_as_val = HashSet::new();
            for expr in &program.exprs {
                Self::scan_fn_used_as_value(expr, &mut used_as_val, true, 0);
            }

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
                        if !list.is_empty()
                            && matches!(list[0], Expr::Atom(Opcode::Fn | Opcode::Export))
                        {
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
                        let _ = Self::collect_locals(
                            b,
                            &fn_sigs,
                            &structs,
                            &mut fscope,
                            &mut flocals,
                            0,
                        );
                    }

                    let mut ret_acc: Option<ValType> = None;
                    for b in f.body {
                        let _ = Self::scan_fn_ret_types(
                            b,
                            &fn_sigs,
                            &structs,
                            &fscope,
                            &mut ret_acc,
                            0,
                        );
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
        }
        if library_mode {
            for name in &library_exports {
                let Some(sig) = fn_sigs.get(name) else {
                    return Err(CodegenError::CompileError(format!(
                        "Export '{}' does not name a declared Fn",
                        name
                    )));
                };
                android_abi::validate_abi_signature(name, sig).map_err(|error| {
                    let span = raw_fns
                        .iter()
                        .find(|function| function.name == *name)
                        .and_then(|function| function.span_node)
                        .map(|node| node.span());
                    attach_error_loc(error, span, &format!("Fn '{name}'"))
                })?;
            }
            for function in &raw_fns {
                for item in function.body {
                    android_abi::validate_abi_body(&function.name, item).map_err(|error| {
                        let span = function.span_node.map(|node| node.span());
                        attach_error_loc(error, span, &format!("Fn '{}'", function.name))
                    })?;
                }
            }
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
        for _ in 0..local_analysis_passes {
            for (stmt_idx, expr) in program.exprs.iter().enumerate() {
                if let Expr::List(list) = expr {
                    if !list.is_empty()
                        && matches!(list[0], Expr::Atom(Opcode::Fn | Opcode::Export))
                    {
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
        if features.has_worker_launch {
            for expr in &program.exprs {
                Self::validate_worker_launch_context(expr, false, false, false, 0)?;
            }
            for function in &raw_fns {
                for item in function.body {
                    Self::validate_worker_launch_context(item, true, false, false, 0)?;
                }
            }
        }
        if features.has_thread {
            for expr in &program.exprs {
                Self::collect_threads(expr, &mut thread_bodies, 0)?;
            }
        }

        let mut serve_workers: Vec<ServeWorkerItem> = Vec::new();
        if features.has_serve {
            for expr in &program.exprs {
                Self::collect_serves(expr, &mut serve_workers, 0)?;
            }
        }
        let has_serve = !serve_workers.is_empty();

        let mut ui_cbs: Vec<UiCbItem> = Vec::new();
        if features.has_ui {
            for expr in &program.exprs {
                Self::collect_ui_cbs(expr, &mut ui_cbs, 0)?;
            }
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
            for _ in 0..local_analysis_passes {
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
                    enums: &enums,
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
                    Self::append_lowered_stmt(&mut fn_body, item, &mut ctx, 4, 0)
                        .map_err(|e| attach_error_loc(e, sp, &format!("Fn '{}'", f.name)))?;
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
            for _ in 0..local_analysis_passes {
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
                enums: &enums,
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
                Self::append_lowered_stmt(&mut cb_body, item, &mut ctx, 4, 0)?;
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
            for _ in 0..local_analysis_passes {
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
                enums: &enums,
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
                Self::append_lowered_stmt(&mut body_code, item, &mut ctx, 4, 0)?;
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
            for _ in 0..local_analysis_passes {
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
                    enums: &enums,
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
                                enums: &enums,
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

        if library_mode {
            out.push_str(&android_abi::emit_abi_support());
            for name in &library_exports {
                top_level.push_str(&android_abi::emit_abi_wrapper(name, &fn_sigs[name]));
            }
        }
        out.push_str(&top_level);

        // 4. Emit main() for executable modules.
        if !library_mode {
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
                    enums: &enums,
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
                        if !list.is_empty()
                            && matches!(list[0], Expr::Atom(Opcode::Fn | Opcode::Export))
                        {
                            continue;
                        }
                    }
                    let sp = spans.and_then(|s| s.get(stmt_idx)).map(|n| n.span());
                    Self::append_lowered_stmt(&mut out, expr, &mut ctx, 4, 0).map_err(|e| {
                        attach_error_loc(e, sp, &format!("statement #{}", stmt_idx + 1))
                    })?;
                }
            }

            out.push_str("    llir_exit_cleanup(llir_v_last, llir_v_client);\n");
            out.push_str("    return llir_ret_code;\n}\n");
        }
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
            ValType::Dyn => format!("{}LlirVal {} = {{ .tag = LLIR_VAL_NIL }};\n", pad, cname),
            ValType::Result => format!("{}LlirVal {} = {{ .tag = LLIR_VAL_NIL }};\n", pad, cname),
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
            ValType::Dyn => format!("static LlirVal {} = {{ .tag = LLIR_VAL_NIL }};\n", cname),
            ValType::Result => format!("static LlirVal {} = {{ .tag = LLIR_VAL_NIL }};\n", cname),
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
}
