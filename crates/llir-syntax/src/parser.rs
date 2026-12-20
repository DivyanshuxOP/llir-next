use crate::ast::{Expr, Opcode, Program};
use crate::lexer::{
    tokenize_fast_with_spans_limited, CompactSpan, FastToken, Lexer, Span, MAX_TOKEN_COUNT,
};
use std::borrow::Cow;
use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::io::Read;
use std::iter::Peekable;
use std::path::{Path, PathBuf};
use std::time::Instant;
use std::vec::IntoIter;

const MAX_PARSE_DEPTH: usize = 512;
const MAX_IMPORT_DEPTH: usize = 16;
const MAX_TOTAL_SOURCE_BYTES: usize = 16 * 1024 * 1024;

struct ImportParseState {
    root_dir: Option<PathBuf>,
    root_file: Option<PathBuf>,
    imported: HashSet<PathBuf>,
    active: HashSet<PathBuf>,
    remaining_source_bytes: usize,
    remaining_tokens: usize,
    measurements: Option<ParseMeasurements>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ParseMeasurements {
    pub source_bytes: usize,
    pub import_bytes: usize,
    pub token_count: usize,
    pub ast_nodes: usize,
    pub lex_ns: u128,
    pub parse_ns: u128,
    pub import_ns: u128,
}

fn count_program_ast_nodes(program: &Program) -> usize {
    let mut count = 0usize;
    let mut stack: Vec<&Expr> = program.exprs.iter().collect();
    while let Some(expr) = stack.pop() {
        count = count.saturating_add(1);
        if let Expr::List(items) = expr {
            stack.extend(items.iter());
        }
    }
    count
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
    parse_streaming(input, MAX_TOKEN_COUNT, false).map(|(program, _, _)| program)
}

pub fn parse_with_spans(input: &str) -> Result<(Program, Vec<SpanNode>), ParseError> {
    let (program, spans, _) = parse_with_spans_limited(input, MAX_TOKEN_COUNT)?;
    Ok((program, spans))
}

fn parse_with_spans_limited(
    input: &str,
    token_limit: usize,
) -> Result<(Program, Vec<SpanNode>, usize), ParseError> {
    let (program, spans, token_count) =
        parse_with_spans_limited_measured(input, token_limit, None)?;
    Ok((program, spans, token_count))
}

fn parse_with_spans_limited_measured(
    input: &str,
    token_limit: usize,
    mut measurements: Option<&mut ParseMeasurements>,
) -> Result<(Program, Vec<SpanNode>, usize), ParseError> {
    if measurements.is_none() {
        return parse_streaming(input, token_limit, true);
    }
    if input.len() > MAX_TOTAL_SOURCE_BYTES {
        return Err(ParseError::SourceLimitExceeded);
    }
    let input = input.trim_start_matches('\u{feff}');
    let lex_started = measurements.as_ref().map(|_| Instant::now());
    let tokens = tokenize_fast_with_spans_limited(input, token_limit)
        .map_err(|e| ParseError::LexError(e.0))?;
    let lex_ns = lex_started
        .map(|started| started.elapsed().as_nanos())
        .unwrap_or(0);
    let token_count = tokens.len();
    if let Some(stats) = measurements.as_mut() {
        stats.token_count = stats.token_count.saturating_add(token_count);
        stats.lex_ns = stats.lex_ns.saturating_add(lex_ns);
    }
    let mut tokens = tokens.into_iter().peekable();
    let mut exprs = Vec::new();
    let mut spans = Vec::new();
    let mut consumed_tokens = 0;

    let parse_started = measurements.as_ref().map(|_| Instant::now());
    while tokens.peek().is_some() {
        let (expr, sp) = parse_expr(&mut tokens, 0, true, &mut consumed_tokens)?;
        exprs.push(expr);
        spans.push(sp.expect("span collection enabled for parse_with_spans"));
    }
    let parse_ns = parse_started
        .map(|started| started.elapsed().as_nanos())
        .unwrap_or(0);
    if let Some(stats) = measurements.as_mut() {
        stats.parse_ns = stats.parse_ns.saturating_add(parse_ns);
    }

    Ok((Program { exprs }, spans, token_count))
}

fn parse_streaming(
    input: &str,
    token_limit: usize,
    collect_spans: bool,
) -> Result<(Program, Vec<SpanNode>, usize), ParseError> {
    if input.len() > MAX_TOTAL_SOURCE_BYTES {
        return Err(ParseError::SourceLimitExceeded);
    }
    let input = input.trim_start_matches('\u{feff}');
    let mut tokens = Lexer::<CompactSpan>::new(input, token_limit).peekable();
    let mut exprs = Vec::new();
    let mut spans = Vec::new();
    let mut token_count = 0;
    let parse_result = (|| {
        while tokens.peek_token()?.is_some() {
            let (expr, span) = parse_expr(&mut tokens, 0, collect_spans, &mut token_count)?;
            exprs.push(expr);
            if let Some(span) = span {
                spans.push(span);
            }
        }
        Ok(())
    })();

    if let Err(parse_error) = parse_result {
        for token in tokens {
            if let Err(lexer_error) = token {
                return Err(ParseError::LexError(lexer_error.0));
            }
        }
        return Err(parse_error);
    }

    Ok((Program { exprs }, spans, token_count))
}

pub fn parse_file_with_spans(path: &Path) -> Result<(Program, Vec<SpanNode>), ParseError> {
    parse_file_with_spans_inner(path, false).map(|(program, spans, _)| (program, spans))
}

pub fn parse_file_with_spans_timed(
    path: &Path,
) -> Result<(Program, Vec<SpanNode>, ParseMeasurements), ParseError> {
    parse_file_with_spans_inner(path, true)
}

fn parse_file_with_spans_inner(
    path: &Path,
    measure: bool,
) -> Result<(Program, Vec<SpanNode>, ParseMeasurements), ParseError> {
    let total_started = measure.then(Instant::now);
    let mut remaining_source_bytes = MAX_TOTAL_SOURCE_BYTES;
    let src = read_source_bounded(path, &mut remaining_source_bytes).map_err(|e| {
        ParseError::ImportError(format!("Failed reading {}: {}", path.display(), e))
    })?;
    let is_llh = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.eq_ignore_ascii_case("llh"))
        .unwrap_or(false);
    let src = if is_llh {
        crate::convert::llh_to_llir(&src).map_err(ParseError::LexError)?
    } else {
        src
    };
    let base_dir = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let mut state = ImportParseState {
        root_dir: None,
        root_file: Some(path.to_path_buf()),
        imported: HashSet::new(),
        active: HashSet::new(),
        remaining_source_bytes,
        remaining_tokens: MAX_TOKEN_COUNT,
        measurements: measure.then_some(ParseMeasurements {
            source_bytes: src.len(),
            ..ParseMeasurements::default()
        }),
    };
    let (program, spans) = parse_with_imports_rec(&src, Some(base_dir), 0, &mut state)?;
    let mut measurements = state.measurements.unwrap_or_default();
    if let Some(started) = total_started {
        measurements.ast_nodes = count_program_ast_nodes(&program);
        measurements.import_ns = started
            .elapsed()
            .as_nanos()
            .saturating_sub(measurements.lex_ns)
            .saturating_sub(measurements.parse_ns);
    }
    Ok((program, spans, measurements))
}

fn import_root(dir: &Path) -> Result<PathBuf, ParseError> {
    let dir = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    fs::canonicalize(dir).map_err(|e| {
        ParseError::ImportError(format!("Cannot resolve import root {}: {e}", dir.display()))
    })
}

pub fn parse_with_imports(
    input: &str,
    base_dir: Option<&Path>,
) -> Result<(Program, Vec<SpanNode>), ParseError> {
    let mut remaining_source_bytes = MAX_TOTAL_SOURCE_BYTES;
    let remaining_tokens = MAX_TOKEN_COUNT;
    consume_source_bytes(input.len(), &mut remaining_source_bytes)?;
    let mut state = ImportParseState {
        root_dir: None,
        root_file: None,
        imported: HashSet::new(),
        active: HashSet::new(),
        remaining_source_bytes,
        remaining_tokens,
        measurements: None,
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

pub fn lookup_embedded_std(rel: &str) -> Option<&'static str> {
    match rel {
        "std/test.llir" => Some(include_str!("../../../std/test.llir")),
        "std/cli.llir" => Some(include_str!("../../../std/cli.llir")),
        "std/json.llir" => Some(include_str!("../../../std/json.llir")),
        "std/http.llir" => Some(include_str!("../../../std/http.llir")),
        "std/sqlite.llir" => Some(include_str!("../../../std/sqlite.llir")),
        "std/db/migrate.llir" => Some(include_str!("../../../std/db/migrate.llir")),
        "std/fs.llir" => Some(include_str!("../../../std/fs.llir")),
        "std/env.llir" => Some(include_str!("../../../std/env.llir")),
        "std/result.llir" => Some(include_str!("../../../std/result.llir")),
        "std/http_client.llir" => Some(include_str!("../../../std/http_client.llir")),
        "std/path.llir" => Some(include_str!("../../../std/path.llir")),
        "std/strings.llir" => Some(include_str!("../../../std/strings.llir")),
        "std/log.llir" => Some(include_str!("../../../std/log.llir")),
        "std/crypto.llir" => Some(include_str!("../../../std/crypto.llir")),
        "std/discord.llir" => Some(include_str!("../../../std/discord.llir")),
        "std/discord/framework.llir" => Some(include_str!("../../../std/discord/framework.llir")),
        "std/android.llir" => Some(include_str!("../../../std/android.llir")),
        "std/android/audio.llir" => Some(include_str!("../../../std/android/audio.llir")),
        "std/net.llir" => Some(include_str!("../../../std/net.llir")),
        "std/sync.llir" => Some(include_str!("../../../std/sync.llir")),
        "std/channel.llir" => Some(include_str!("../../../std/channel.llir")),
        "std/task.llir" => Some(include_str!("../../../std/task.llir")),
        "std/ffi.llir" => Some(include_str!("../../../std/ffi.llir")),
        "std/ui_sdl3.llir" => Some(include_str!("../../../std/ui_sdl3.llir")),
        "std/web/cookie.llir" => Some(include_str!("../../../std/web/cookie.llir")),
        "std/web/form.llir" => Some(include_str!("../../../std/web/form.llir")),
        "std/web/html.llir" => Some(include_str!("../../../std/web/html.llir")),
        "std/web/session.llir" => Some(include_str!("../../../std/web/session.llir")),
        "std/web/openapi.llir" => Some(include_str!("../../../std/web/openapi.llir")),
        "std/web/jobs.llir" => Some(include_str!("../../../std/web/jobs.llir")),
        "std/web/middleware.llir" => Some(include_str!("../../../std/web/middleware.llir")),
        "std/web/http.llir" => Some(include_str!("../../../std/web/http.llir")),
        "std/web/security.llir" => Some(include_str!("../../../std/web/security.llir")),
        "std/web/static.llir" => Some(include_str!("../../../std/web/static.llir")),
        "std/http/sse.llir" => Some(include_str!("../../../std/http/sse.llir")),
        "std/metrics.llir" => Some(include_str!("../../../std/metrics.llir")),
        "std/cli/args.llir" => Some(include_str!("../../../std/cli/args.llir")),
        "std/ui.llir" => Some(include_str!("../../../std/ui.llir")),
        "std/ui/layout.llir" => Some(include_str!("../../../std/ui/layout.llir")),
        "std/ui/state.llir" => Some(include_str!("../../../std/ui/state.llir")),
        _ => None,
    }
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
    let (raw_prog, raw_spans, token_count) = parse_with_spans_limited_measured(
        input,
        state.remaining_tokens,
        state.measurements.as_mut(),
    )?;
    state.remaining_tokens -= token_count;
    if !raw_prog
        .exprs
        .iter()
        .any(|expr| import_form(expr).is_some())
    {
        return Ok((raw_prog, raw_spans));
    }

    let mut out_exprs = Vec::new();
    let mut out_spans = Vec::new();

    for (expr, sp_node) in raw_prog.exprs.into_iter().zip(raw_spans) {
        if let Some(list) = import_form(&expr) {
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
            if state.root_dir.is_none() {
                state.root_dir = Some(import_root(dir)?);
                if let Some(root_file) = state.root_file.take() {
                    if let Ok(canon) = fs::canonicalize(root_file) {
                        state.imported.insert(canon.clone());
                        state.active.insert(canon);
                    }
                }
            }
            let target = dir.join(rel_path);
            if !target.exists() {
                if let Some(std_src) = lookup_embedded_std(rel) {
                    let std_key = PathBuf::from(format!("__llir_std__/{rel}"));
                    if !state.imported.insert(std_key) {
                        continue;
                    }
                    consume_source_bytes(std_src.len(), &mut state.remaining_source_bytes)?;
                    if let Some(stats) = state.measurements.as_mut() {
                        stats.source_bytes = stats.source_bytes.saturating_add(std_src.len());
                        stats.import_bytes = stats.import_bytes.saturating_add(std_src.len());
                    }
                    let (sub_prog, sub_spans) =
                        parse_with_imports_rec(std_src, base_dir, import_depth + 1, state)?;
                    out_exprs.extend(sub_prog.exprs);
                    out_spans.extend(sub_spans);
                    continue;
                }
            }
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
            if let Some(stats) = state.measurements.as_mut() {
                stats.source_bytes = stats.source_bytes.saturating_add(child_src.len());
                stats.import_bytes = stats.import_bytes.saturating_add(child_src.len());
            }
            state.active.insert(canon.clone());
            let (sub_prog, sub_spans) =
                parse_with_imports_rec(&child_src, canon.parent(), import_depth + 1, state)?;
            state.active.remove(&canon);
            out_exprs.extend(sub_prog.exprs);
            out_spans.extend(sub_spans);
            continue;
        }
        out_exprs.push(expr);
        out_spans.push(sp_node);
    }

    Ok((Program { exprs: out_exprs }, out_spans))
}

fn import_form(expr: &Expr) -> Option<&[Expr]> {
    match expr {
        Expr::List(list) if list.first() == Some(&Expr::Atom(Opcode::Import)) => Some(list),
        _ => None,
    }
}

trait TokenFeed<'a> {
    fn peek_token(&mut self) -> Result<Option<&(FastToken<'a>, CompactSpan)>, ParseError>;
    fn take_token(&mut self) -> Result<Option<(FastToken<'a>, CompactSpan)>, ParseError>;
}

impl<'a> TokenFeed<'a> for Peekable<Lexer<'a, CompactSpan>> {
    fn peek_token(&mut self) -> Result<Option<&(FastToken<'a>, CompactSpan)>, ParseError> {
        match self.peek() {
            Some(Ok(token)) => Ok(Some(token)),
            Some(Err(error)) => Err(ParseError::LexError(error.0.clone())),
            None => Ok(None),
        }
    }

    fn take_token(&mut self) -> Result<Option<(FastToken<'a>, CompactSpan)>, ParseError> {
        match self.next() {
            Some(Ok(token)) => Ok(Some(token)),
            Some(Err(error)) => Err(ParseError::LexError(error.0)),
            None => Ok(None),
        }
    }
}

impl<'a> TokenFeed<'a> for Peekable<IntoIter<(FastToken<'a>, CompactSpan)>> {
    fn peek_token(&mut self) -> Result<Option<&(FastToken<'a>, CompactSpan)>, ParseError> {
        Ok(self.peek())
    }

    fn take_token(&mut self) -> Result<Option<(FastToken<'a>, CompactSpan)>, ParseError> {
        Ok(self.next())
    }
}

fn parse_expr<'a, T: TokenFeed<'a>>(
    tokens: &mut T,
    depth: usize,
    collect_spans: bool,
    consumed_tokens: &mut usize,
) -> Result<(Expr, Option<SpanNode>), ParseError> {
    if depth > MAX_PARSE_DEPTH {
        if let Some((_, sp)) = tokens.peek_token()? {
            return Err(ParseError::UnexpectedToken(format!(
                "{}:{}: Maximum nesting depth ({}) exceeded",
                sp.line, sp.col, MAX_PARSE_DEPTH
            )));
        }
        return Err(ParseError::MaxDepthExceeded);
    }
    let (tok, sp) = tokens.take_token()?.ok_or(ParseError::UnexpectedEof)?;
    *consumed_tokens = consumed_tokens.saturating_add(1);
    match tok {
        FastToken::LParen => {
            let open_sp = sp.to_span();
            let mut list = Vec::new();
            let mut sp_list = if collect_spans {
                Some(Vec::new())
            } else {
                None
            };
            loop {
                if matches!(tokens.peek_token()?, Some((FastToken::RParen, _))) {
                    tokens.take_token()?;
                    *consumed_tokens = consumed_tokens.saturating_add(1);
                    let span = sp_list.map(|children| SpanNode::List(open_sp, children));
                    return Ok((Expr::List(list), span));
                }
                if tokens.peek_token()?.is_none() {
                    return Err(ParseError::UnexpectedToken(format!(
                        "{}:{}: Unclosed '(' (unexpected end of file)",
                        open_sp.line, open_sp.col
                    )));
                }
                let (elem, elem_sp) =
                    parse_expr(tokens, depth + 1, collect_spans, consumed_tokens)?;
                list.push(elem);
                if let (Some(children), Some(elem_span)) = (&mut sp_list, elem_sp) {
                    children.push(elem_span);
                }
            }
        }
        FastToken::RParen => Err(ParseError::UnexpectedToken(format!(
            "{}:{}: Unexpected ')'",
            sp.line, sp.col
        ))),
        FastToken::Integer(n) => Ok((
            Expr::Atom(Opcode::ConstI32(n)),
            if collect_spans {
                Some(SpanNode::Atom(sp.to_span()))
            } else {
                None
            },
        )),
        FastToken::Float(f) => Ok((
            Expr::Atom(Opcode::ConstF64(f)),
            if collect_spans {
                Some(SpanNode::Atom(sp.to_span()))
            } else {
                None
            },
        )),
        FastToken::StringLit(s) => Ok((
            Expr::Atom(Opcode::ConstStr(s.into_owned())),
            if collect_spans {
                Some(SpanNode::Atom(sp.to_span()))
            } else {
                None
            },
        )),
        FastToken::Symbol(s) => Ok((
            symbol_to_expr(s),
            if collect_spans {
                Some(SpanNode::Atom(sp.to_span()))
            } else {
                None
            },
        )),
    }
}

#[inline(never)]
fn symbol_to_expr(s: Cow<'_, str>) -> Expr {
    match s.as_ref() {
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
        "RespHeader" => Expr::Atom(Opcode::RespHeader),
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
        "HttpRespHeader" => Expr::Atom(Opcode::HttpRespHeader),
        "KVSet" => Expr::Atom(Opcode::KVSet),
        "KVGet" => Expr::Atom(Opcode::KVGet),
        "SQL" => Expr::Atom(Opcode::SQL),
        "SQLExec" => Expr::Atom(Opcode::SQLExec),
        "SQLId" => Expr::Atom(Opcode::SQLId),
        "SQLTxBegin" => Expr::Atom(Opcode::SQLTxBegin),
        "SQLTxExec" => Expr::Atom(Opcode::SQLTxExec),
        "SQLTxQuery" => Expr::Atom(Opcode::SQLTxQuery),
        "SQLTxCommit" => Expr::Atom(Opcode::SQLTxCommit),
        "SQLTxRollback" => Expr::Atom(Opcode::SQLTxRollback),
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
        "ByteAt" => Expr::Atom(Opcode::ByteAt),
        "Chr" => Expr::Atom(Opcode::Chr),
        "SBNew" => Expr::Atom(Opcode::SBNew),
        "SBPush" => Expr::Atom(Opcode::SBPush),
        "SBStr" => Expr::Atom(Opcode::SBStr),
        "SBLen" => Expr::Atom(Opcode::SBLen),
        "SBFree" => Expr::Atom(Opcode::SBFree),
        "Ends" => Expr::Atom(Opcode::Ends),
        "Trim" => Expr::Atom(Opcode::Trim),
        "Lower" => Expr::Atom(Opcode::Lower),
        "Upper" => Expr::Atom(Opcode::Upper),
        "Rep" => Expr::Atom(Opcode::Rep),
        "UrlEnc" => Expr::Atom(Opcode::UrlEnc),
        "UrlDec" => Expr::Atom(Opcode::UrlDec),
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
        "FSumInts" => Expr::Atom(Opcode::FSumInts),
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
        "WSCloseCode" => Expr::Atom(Opcode::WSCloseCode),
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
        "UnwrapOr" => Expr::Atom(Opcode::UnwrapOr),
        "Shared" => Expr::Atom(Opcode::Shared),
        "Share" => Expr::Atom(Opcode::Share),
        "Weak" => Expr::Atom(Opcode::Weak),
        "Upgrade" => Expr::Atom(Opcode::Upgrade),
        "SharedGet" => Expr::Atom(Opcode::SharedGet),
        "Drop" => Expr::Atom(Opcode::Drop),
        "MutexNew" => Expr::Atom(Opcode::MutexNew),
        "MutexLock" => Expr::Atom(Opcode::MutexLock),
        "MutexUnlock" => Expr::Atom(Opcode::MutexUnlock),
        "MutexDrop" => Expr::Atom(Opcode::MutexDrop),
        "ChanNew" => Expr::Atom(Opcode::ChanNew),
        "ChanSend" => Expr::Atom(Opcode::ChanSend),
        "ChanRecv" => Expr::Atom(Opcode::ChanRecv),
        "ChanClose" => Expr::Atom(Opcode::ChanClose),
        "ChanDrop" => Expr::Atom(Opcode::ChanDrop),
        "WaitTasks" => Expr::Atom(Opcode::WaitTasks),
        "FFIOpen" => Expr::Atom(Opcode::FFIOpen),
        "FFISym" => Expr::Atom(Opcode::FFISym),
        "FFICall0" => Expr::Atom(Opcode::FFICall0),
        "FFICall1" => Expr::Atom(Opcode::FFICall1),
        "FFICall2" => Expr::Atom(Opcode::FFICall2),
        "FFIClose" => Expr::Atom(Opcode::FFIClose),
        "SdlOpen" => Expr::Atom(Opcode::SdlOpen),
        "SdlPollQuit" => Expr::Atom(Opcode::SdlPollQuit),
        "SdlClear" => Expr::Atom(Opcode::SdlClear),
        "SdlRect" => Expr::Atom(Opcode::SdlRect),
        "SdlPresent" => Expr::Atom(Opcode::SdlPresent),
        "SdlClose" => Expr::Atom(Opcode::SdlClose),
        "SdlText" => Expr::Atom(Opcode::SdlText),
        "SdlSetVsync" => Expr::Atom(Opcode::SdlSetVsync),
        "SdlMouseX" => Expr::Atom(Opcode::SdlMouseX),
        "SdlMouseY" => Expr::Atom(Opcode::SdlMouseY),
        "SdlWheel" => Expr::Atom(Opcode::SdlWheel),
        "SdlEdit" => Expr::Atom(Opcode::SdlEdit),
        "SdlMouseDown" => Expr::Atom(Opcode::SdlMouseDown),
        "SdlKeyDown" => Expr::Atom(Opcode::SdlKeyDown),
        "Struct" => Expr::Atom(Opcode::Struct),
        "Enum" => Expr::Atom(Opcode::Enum),
        "Variant" => Expr::Atom(Opcode::Variant),
        "Match" => Expr::Atom(Opcode::Match),
        "New" => Expr::Atom(Opcode::New),
        "Field" => Expr::Atom(Opcode::Field),
        "FieldSet" => Expr::Atom(Opcode::FieldSet),
        "Fn" => Expr::Atom(Opcode::Fn),
        "Export" => Expr::Atom(Opcode::Export),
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
        _ => Expr::Ident(s.into_owned()),
    }
}
