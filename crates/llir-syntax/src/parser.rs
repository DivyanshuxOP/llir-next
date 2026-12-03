use crate::ast::{Expr, Opcode, Program};
use crate::lexer::{tokenize_with_spans_limited, Span, Token, MAX_TOKEN_COUNT};
use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_PARSE_DEPTH: usize = 512;
const MAX_IMPORT_DEPTH: usize = 16;
const MAX_TOTAL_SOURCE_BYTES: usize = 16 * 1024 * 1024;

struct ImportParseState {
    root_dir: Option<PathBuf>,
    imported: HashSet<PathBuf>,
    active: HashSet<PathBuf>,
    remaining_source_bytes: usize,
    remaining_tokens: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ParseError {
    LexError(String),
    UnexpectedEof,
    UnexpectedToken(String),
    MaxDepthExceeded,
    SourceLimitExceeded,
    ImportError(String),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::LexError(msg) => write!(f, "{}", msg),
            ParseError::UnexpectedEof => write!(f, "Unexpected end of file"),
            ParseError::UnexpectedToken(msg) => write!(f, "{}", msg),
            ParseError::MaxDepthExceeded => {
                write!(f, "Maximum nesting depth ({}) exceeded", MAX_PARSE_DEPTH)
            }
            ParseError::SourceLimitExceeded => write!(
                f,
                "Source exceeds {} MiB limit",
                MAX_TOTAL_SOURCE_BYTES / (1024 * 1024)
            ),
            ParseError::ImportError(msg) => write!(f, "{}", msg),
        }
    }
}

#[derive(Debug, Clone)]
pub enum SpanNode {
    Atom(Span),
    List(Span, Vec<SpanNode>),
}

impl SpanNode {
    pub fn span(&self) -> Span {
        match self {
            SpanNode::Atom(s) => *s,
            SpanNode::List(s, _) => *s,
        }
    }

    pub fn child(&self, idx: usize) -> Option<&SpanNode> {
        match self {
            SpanNode::List(_, children) => children.get(idx),
            SpanNode::Atom(_) => None,
        }
    }
}

pub fn parse(input: &str) -> Result<Program, ParseError> {
    if input.len() > MAX_TOTAL_SOURCE_BYTES {
        return Err(ParseError::SourceLimitExceeded);
    }
    let tokens = tokenize_with_spans_limited(input, MAX_TOKEN_COUNT)
        .map_err(|e| ParseError::LexError(e.0))?;
    let mut cursor = 0;
    let mut exprs = Vec::new();
    while cursor < tokens.len() {
        let (expr, _, next_cursor) = parse_expr(&tokens, cursor, 0, false)?;
        exprs.push(expr);
        cursor = next_cursor;
    }
    Ok(Program { exprs })
}

pub fn parse_with_spans(input: &str) -> Result<(Program, Vec<SpanNode>), ParseError> {
    let (program, spans, _) = parse_with_spans_limited(input, MAX_TOKEN_COUNT)?;
    Ok((program, spans))
}

fn parse_with_spans_limited(
    input: &str,
    token_limit: usize,
) -> Result<(Program, Vec<SpanNode>, usize), ParseError> {
    if input.len() > MAX_TOTAL_SOURCE_BYTES {
        return Err(ParseError::SourceLimitExceeded);
    }
    let tokens =
        tokenize_with_spans_limited(input, token_limit).map_err(|e| ParseError::LexError(e.0))?;
    let token_count = tokens.len();
    let mut cursor = 0;
    let mut exprs = Vec::new();
    let mut spans = Vec::new();

    while cursor < tokens.len() {
        let (expr, sp, next_cursor) = parse_expr(&tokens, cursor, 0, true)?;
        exprs.push(expr);
        spans.push(sp.expect("span collection enabled for parse_with_spans"));
        cursor = next_cursor;
    }

    Ok((Program { exprs }, spans, token_count))
}

pub fn parse_file_with_spans(path: &Path) -> Result<(Program, Vec<SpanNode>), ParseError> {
    let mut remaining_source_bytes = MAX_TOTAL_SOURCE_BYTES;
    let src = read_source_bounded(path, &mut remaining_source_bytes).map_err(|e| {
        ParseError::ImportError(format!("Failed reading {}: {}", path.display(), e))
    })?;
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let canon_root = fs::canonicalize(base_dir).ok();
    let mut state = ImportParseState {
        root_dir: canon_root,
        imported: HashSet::new(),
        active: HashSet::new(),
        remaining_source_bytes,
        remaining_tokens: MAX_TOKEN_COUNT,
    };
    if let Ok(canon) = fs::canonicalize(path) {
        state.imported.insert(canon.clone());
        state.active.insert(canon);
    }
    parse_with_imports_rec(&src, Some(base_dir), 0, &mut state)
}

pub fn parse_with_imports(
    input: &str,
    base_dir: Option<&Path>,
) -> Result<(Program, Vec<SpanNode>), ParseError> {
    let mut remaining_source_bytes = MAX_TOTAL_SOURCE_BYTES;
    let remaining_tokens = MAX_TOKEN_COUNT;
    consume_source_bytes(input.len(), &mut remaining_source_bytes)?;
    let mut state = ImportParseState {
        root_dir: base_dir.and_then(|d| fs::canonicalize(d).ok()),
        imported: HashSet::new(),
        active: HashSet::new(),
        remaining_source_bytes,
        remaining_tokens,
    };
    parse_with_imports_rec(input, base_dir, 0, &mut state)
}

fn consume_source_bytes(
    source_bytes: usize,
    remaining_source_bytes: &mut usize,
) -> Result<(), ParseError> {
    if source_bytes > *remaining_source_bytes {
        return Err(ParseError::ImportError(format!(
            "Total source and imported files exceed {} MiB limit",
            MAX_TOTAL_SOURCE_BYTES / (1024 * 1024)
        )));
    }
    *remaining_source_bytes -= source_bytes;
    Ok(())
}

fn read_source_bounded(path: &Path, remaining_source_bytes: &mut usize) -> Result<String, String> {
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let read_limit = (*remaining_source_bytes as u64).saturating_add(1);
    let mut source = Vec::new();
    file.take(read_limit)
        .read_to_end(&mut source)
        .map_err(|e| e.to_string())?;
    if source.len() > *remaining_source_bytes {
        return Err(format!(
            "total source and imported files exceed {} MiB limit",
            MAX_TOTAL_SOURCE_BYTES / (1024 * 1024)
        ));
    }
    let source = String::from_utf8(source).map_err(|e| e.to_string())?;
    *remaining_source_bytes -= source.len();
    Ok(source)
}

fn parse_with_imports_rec(
    input: &str,
    base_dir: Option<&Path>,
    import_depth: usize,
    state: &mut ImportParseState,
) -> Result<(Program, Vec<SpanNode>), ParseError> {
    if import_depth > MAX_IMPORT_DEPTH {
        return Err(ParseError::ImportError(format!(
            "Maximum Import nesting depth ({}) exceeded",
            MAX_IMPORT_DEPTH
        )));
    }
    let (raw_prog, raw_spans, token_count) =
        parse_with_spans_limited(input, state.remaining_tokens)?;
    state.remaining_tokens -= token_count;
    let mut out_exprs = Vec::new();
    let mut out_spans = Vec::new();

    for (expr, sp_node) in raw_prog.exprs.into_iter().zip(raw_spans) {
        if let Expr::List(ref list) = expr {
            if !list.is_empty() && list[0] == Expr::Atom(Opcode::Import) {
                let sp = sp_node.span();
                if list.len() != 2 {
                    return Err(ParseError::ImportError(format!(
                        "{}:{}: Import expects (Import \"path.llir\")",
                        sp.line, sp.col
                    )));
                }
                let rel = match &list[1] {
                    Expr::Atom(Opcode::ConstStr(s)) if !s.is_empty() => s.as_str(),
                    _ => {
                        return Err(ParseError::ImportError(format!(
                            "{}:{}: Import path must be a non-empty string literal",
                            sp.line, sp.col
                        )));
                    }
                };
                if rel.contains('\0') {
                    return Err(ParseError::ImportError(format!(
                        "{}:{}: Import path cannot contain NUL byte",
                        sp.line, sp.col
                    )));
                }
                let rel_path = Path::new(rel);
                if rel_path.is_absolute()
                    || rel_path.components().any(|c| {
                        matches!(
                            c,
                            std::path::Component::Prefix(_) | std::path::Component::RootDir
                        )
                    })
                {
                    return Err(ParseError::ImportError(format!(
                        "{}:{}: Absolute Import path '{}' is forbidden",
                        sp.line, sp.col, rel
                    )));
                }
                let dir = base_dir.ok_or_else(|| {
                    ParseError::ImportError(format!(
                        "{}:{}: Import requires a source file base directory",
                        sp.line, sp.col
                    ))
                })?;
                let target = dir.join(rel_path);
                let canon = fs::canonicalize(&target).map_err(|e| {
                    ParseError::ImportError(format!(
                        "{}:{}: Cannot resolve Import '{}': {}",
                        sp.line,
                        sp.col,
                        target.display(),
                        e
                    ))
                })?;
                if let Some(root) = state.root_dir.as_deref() {
                    if !canon.starts_with(root) {
                        return Err(ParseError::ImportError(format!(
                            "{}:{}: Import '{}' escapes project root directory",
                            sp.line, sp.col, rel
                        )));
                    }
                }
                if state.active.contains(&canon) {
                    return Err(ParseError::ImportError(format!(
                        "{}:{}: Circular Import detected for '{}'",
                        sp.line, sp.col, rel
                    )));
                }
                if !state.imported.insert(canon.clone()) {
                    continue;
                }
                let child_src = read_source_bounded(&canon, &mut state.remaining_source_bytes)
                    .map_err(|e| {
                        ParseError::ImportError(format!(
                            "{}:{}: Failed reading Import '{}': {}",
                            sp.line, sp.col, rel, e
                        ))
                    })?;
                state.active.insert(canon.clone());
                let (sub_prog, sub_spans) =
                    parse_with_imports_rec(&child_src, canon.parent(), import_depth + 1, state)?;
                state.active.remove(&canon);
                out_exprs.extend(sub_prog.exprs);
                out_spans.extend(sub_spans);
                continue;
            }
        }
        out_exprs.push(expr);
        out_spans.push(sp_node);
    }

    Ok((Program { exprs: out_exprs }, out_spans))
}

fn parse_expr(
    tokens: &[(Token, Span)],
    cursor: usize,
    depth: usize,
    collect_spans: bool,
) -> Result<(Expr, Option<SpanNode>, usize), ParseError> {
    if depth > MAX_PARSE_DEPTH {
        if let Some((_, sp)) = tokens.get(cursor) {
            return Err(ParseError::UnexpectedToken(format!(
                "{}:{}: Maximum nesting depth ({}) exceeded",
                sp.line, sp.col, MAX_PARSE_DEPTH
            )));
        }
        return Err(ParseError::MaxDepthExceeded);
    }
    if cursor >= tokens.len() {
        return Err(ParseError::UnexpectedEof);
    }

    let (tok, sp) = &tokens[cursor];
    match tok {
        Token::LParen => {
            let open_sp = *sp;
            let mut list = Vec::new();
            let mut sp_list = if collect_spans {
                Some(Vec::new())
            } else {
                None
            };
            let mut current = cursor + 1;
            while current < tokens.len() {
                if let Token::RParen = tokens[current].0 {
                    let span = sp_list.map(|children| SpanNode::List(open_sp, children));
                    return Ok((Expr::List(list), span, current + 1));
                }
                let (elem, elem_sp, next) = parse_expr(tokens, current, depth + 1, collect_spans)?;
                list.push(elem);
                if let (Some(children), Some(elem_span)) = (&mut sp_list, elem_sp) {
                    children.push(elem_span);
                }
                current = next;
            }
            Err(ParseError::UnexpectedToken(format!(
                "{}:{}: Unclosed '(' (unexpected end of file)",
                open_sp.line, open_sp.col
            )))
        }
        Token::RParen => Err(ParseError::UnexpectedToken(format!(
            "{}:{}: Unexpected ')'",
            sp.line, sp.col
        ))),
        Token::Integer(n) => Ok((
            Expr::Atom(Opcode::ConstI32(*n)),
            if collect_spans {
                Some(SpanNode::Atom(*sp))
            } else {
                None
            },
            cursor + 1,
        )),
        Token::Float(f) => Ok((
            Expr::Atom(Opcode::ConstF64(*f)),
            if collect_spans {
                Some(SpanNode::Atom(*sp))
            } else {
                None
            },
            cursor + 1,
        )),
        Token::StringLit(s) => Ok((
            Expr::Atom(Opcode::ConstStr(s.clone())),
            if collect_spans {
                Some(SpanNode::Atom(*sp))
            } else {
                None
            },
            cursor + 1,
        )),
        Token::Symbol(s) => Ok((
            symbol_to_expr(s),
            if collect_spans {
                Some(SpanNode::Atom(*sp))
            } else {
                None
            },
            cursor + 1,
        )),
    }
}

#[inline(never)]
fn symbol_to_expr(s: &str) -> Expr {
    match s {
        "S" => Expr::Atom(Opcode::Socket),
        "B" => Expr::Atom(Opcode::Bind),
        "L" => Expr::Atom(Opcode::Listen),
        "A" => Expr::Atom(Opcode::Accept),
        "W" => Expr::Atom(Opcode::Write),
        "R" => Expr::Atom(Opcode::Read),
        "C" => Expr::Atom(Opcode::Close),
        "ReadReq" => Expr::Atom(Opcode::ReadReq),
        "ReqMethod" => Expr::Atom(Opcode::ReqMethod),
        "ReqPath" => Expr::Atom(Opcode::ReqPath),
        "ReqBody" => Expr::Atom(Opcode::ReqBody),
        "Resp" => Expr::Atom(Opcode::Resp),
        "Serve" => Expr::Atom(Opcode::Serve),
        "ServeTLS" => Expr::Atom(Opcode::ServeTLS),
        "Route" => Expr::Atom(Opcode::Route),
        "Param" => Expr::Atom(Opcode::Param),
        "ReqQuery" => Expr::Atom(Opcode::ReqQuery),
        "ReqHeader" => Expr::Atom(Opcode::ReqHeader),
        "ReqId" => Expr::Atom(Opcode::ReqId),
        "HttpHeader" => Expr::Atom(Opcode::HttpHeader),
        "RespFile" => Expr::Atom(Opcode::RespFile),
        "ArgCount" => Expr::Atom(Opcode::ArgCount),
        "ArgGet" => Expr::Atom(Opcode::ArgGet),
        "Http" => Expr::Atom(Opcode::Http),
        "HttpStatus" => Expr::Atom(Opcode::HttpStatus),
        "KVSet" => Expr::Atom(Opcode::KVSet),
        "KVGet" => Expr::Atom(Opcode::KVGet),
        "SQL" => Expr::Atom(Opcode::SQL),
        "SQLExec" => Expr::Atom(Opcode::SQLExec),
        "SQLId" => Expr::Atom(Opcode::SQLId),
        "JGet" => Expr::Atom(Opcode::JGet),
        "JPath" => Expr::Atom(Opcode::JPath),
        "JDec" => Expr::Atom(Opcode::JDec),
        "JEnc" => Expr::Atom(Opcode::JEnc),
        "Cat" => Expr::Atom(Opcode::Cat),
        "Len" => Expr::Atom(Opcode::Len),
        "EqS" => Expr::Atom(Opcode::EqS),
        "EqSCT" => Expr::Atom(Opcode::EqSCT),
        "Has" => Expr::Atom(Opcode::Has),
        "Str" => Expr::Atom(Opcode::Str),
        "Int" => Expr::Atom(Opcode::IntCast),
        "Flt" => Expr::Atom(Opcode::FltCast),
        "Round" => Expr::Atom(Opcode::Round),
        "Sub" => Expr::Atom(Opcode::SubStr),
        "Idx" => Expr::Atom(Opcode::Idx),
        "Split" => Expr::Atom(Opcode::Split),
        "Words" => Expr::Atom(Opcode::Words),
        "Join" => Expr::Atom(Opcode::Join),
        "Starts" => Expr::Atom(Opcode::Starts),
        "Ends" => Expr::Atom(Opcode::Ends),
        "Trim" => Expr::Atom(Opcode::Trim),
        "Lower" => Expr::Atom(Opcode::Lower),
        "Upper" => Expr::Atom(Opcode::Upper),
        "Rep" => Expr::Atom(Opcode::Rep),
        "UrlEnc" => Expr::Atom(Opcode::UrlEnc),
        "Vec" => Expr::Atom(Opcode::VecNew),
        "V" => Expr::Atom(Opcode::VecLit),
        "Push" => Expr::Atom(Opcode::Push),
        "VGet" => Expr::Atom(Opcode::VGet),
        "VSet" => Expr::Atom(Opcode::VSet),
        "VLen" => Expr::Atom(Opcode::VLen),
        "Map" => Expr::Atom(Opcode::MapNew),
        "M" => Expr::Atom(Opcode::MapLit),
        "MSet" => Expr::Atom(Opcode::MSet),
        "MGet" => Expr::Atom(Opcode::MGet),
        "MDel" => Expr::Atom(Opcode::MDel),
        "MHas" => Expr::Atom(Opcode::MHas),
        "MKeys" => Expr::Atom(Opcode::MKeys),
        "Each" => Expr::Atom(Opcode::Each),
        "FW" => Expr::Atom(Opcode::FileWrite),
        "FR" => Expr::Atom(Opcode::FileRead),
        "FA" => Expr::Atom(Opcode::FileAppend),
        "FE" => Expr::Atom(Opcode::FileExists),
        "Mkdir" => Expr::Atom(Opcode::Mkdir),
        "Dir" => Expr::Atom(Opcode::DirList),
        "SHA256" => Expr::Atom(Opcode::SHA256),
        "HMAC" => Expr::Atom(Opcode::HMAC),
        "B64Enc" => Expr::Atom(Opcode::B64Enc),
        "B64Dec" => Expr::Atom(Opcode::B64Dec),
        "WSConnect" => Expr::Atom(Opcode::WSConnect),
        "WSSend" => Expr::Atom(Opcode::WSSend),
        "WSRecv" => Expr::Atom(Opcode::WSRecv),
        "WSPoll" => Expr::Atom(Opcode::WSPoll),
        "WSEof" => Expr::Atom(Opcode::WSEof),
        "WSClose" => Expr::Atom(Opcode::WSClose),
        "RxMatch" => Expr::Atom(Opcode::RxMatch),
        "RxFind" => Expr::Atom(Opcode::RxFind),
        "RxRep" => Expr::Atom(Opcode::RxRep),
        "CSVDec" => Expr::Atom(Opcode::CSVDec),
        "CSVEnc" => Expr::Atom(Opcode::CSVEnc),
        "GPUInfo" => Expr::Atom(Opcode::GPUInfo),
        "GPUAvailable" => Expr::Atom(Opcode::GPUAvailable),
        "GPUAdd" => Expr::Atom(Opcode::GPUAdd),
        "GPUMul" => Expr::Atom(Opcode::GPUMul),
        "GPUDot" => Expr::Atom(Opcode::GPUDot),
        "GPUMatMul" => Expr::Atom(Opcode::GPUMatMul),
        "GPUKernel" => Expr::Atom(Opcode::GPUKernel),
        "Msg" => Expr::Atom(Opcode::MsgBox),
        "Win" => Expr::Atom(Opcode::Win),
        "UILabel" => Expr::Atom(Opcode::UILabel),
        "UIInput" => Expr::Atom(Opcode::UIInput),
        "UIText" => Expr::Atom(Opcode::UIText),
        "UIButton" => Expr::Atom(Opcode::UIButton),
        "UICheck" => Expr::Atom(Opcode::UICheck),
        "UIList" => Expr::Atom(Opcode::UIList),
        "UIGet" => Expr::Atom(Opcode::UIGet),
        "UISet" => Expr::Atom(Opcode::UISet),
        "UIAdd" => Expr::Atom(Opcode::UIAdd),
        "UIClear" => Expr::Atom(Opcode::UIClear),
        "UIEnable" => Expr::Atom(Opcode::UIEnable),
        "UIChecked" => Expr::Atom(Opcode::UIChecked),
        "T" => Expr::Atom(Opcode::Thread),
        "Loop" => Expr::Atom(Opcode::Loop),
        "While" => Expr::Atom(Opcode::While),
        "For" => Expr::Atom(Opcode::For),
        "Break" => Expr::Atom(Opcode::Break),
        "Continue" => Expr::Atom(Opcode::Continue),
        "Import" => Expr::Atom(Opcode::Import),
        "If" => Expr::Atom(Opcode::If),
        "Do" => Expr::Atom(Opcode::Do),
        "Sleep" => Expr::Atom(Opcode::Sleep),
        "Ret" => Expr::Atom(Opcode::Ret),
        "Ok" => Expr::Atom(Opcode::Ok),
        "Fail" => Expr::Atom(Opcode::Fail),
        "Result" => Expr::Atom(Opcode::Result),
        "IsOk" => Expr::Atom(Opcode::IsOk),
        "ResultValue" => Expr::Atom(Opcode::ResultValue),
        "ResultError" => Expr::Atom(Opcode::ResultError),
        "Try" => Expr::Atom(Opcode::Try),
        "Struct" => Expr::Atom(Opcode::Struct),
        "New" => Expr::Atom(Opcode::New),
        "Field" => Expr::Atom(Opcode::Field),
        "FieldSet" => Expr::Atom(Opcode::FieldSet),
        "Fn" => Expr::Atom(Opcode::Fn),
        "Call" => Expr::Atom(Opcode::Call),
        "Arr" => Expr::Atom(Opcode::Arr),
        "Put" => Expr::Atom(Opcode::Put),
        "Get" => Expr::Atom(Opcode::Get),
        "Exec" => Expr::Atom(Opcode::Exec),
        "Sh" => Expr::Atom(Opcode::Sh),
        "Env" => Expr::Atom(Opcode::Env),
        "Epoch" => Expr::Atom(Opcode::Epoch),
        "TParse" => Expr::Atom(Opcode::TParse),
        "TFmt" => Expr::Atom(Opcode::TFmt),
        "UUID" => Expr::Atom(Opcode::UUID),
        "Err" => Expr::Atom(Opcode::Err),
        "ErrClr" => Expr::Atom(Opcode::ErrClr),
        "Set" => Expr::Atom(Opcode::Set),
        "P" => Expr::Atom(Opcode::Print),
        "+" => Expr::Atom(Opcode::Add),
        "-" => Expr::Atom(Opcode::Sub),
        "*" => Expr::Atom(Opcode::Mul),
        "/" => Expr::Atom(Opcode::Div),
        "%" => Expr::Atom(Opcode::Mod),
        "==" => Expr::Atom(Opcode::Eq),
        "!=" => Expr::Atom(Opcode::Neq),
        "<" => Expr::Atom(Opcode::Lt),
        "<=" => Expr::Atom(Opcode::Lte),
        ">" => Expr::Atom(Opcode::Gt),
        ">=" => Expr::Atom(Opcode::Gte),
        "And" => Expr::Atom(Opcode::And),
        "Or" => Expr::Atom(Opcode::Or),
        "Not" => Expr::Atom(Opcode::Not),
        _ => Expr::Ident(s.to_string()),
    }
}
