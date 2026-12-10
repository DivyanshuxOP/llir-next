use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};

use llir_syntax::ast::{Expr, Opcode};
use llir_syntax::formatter::format_source;
use llir_syntax::parser::{parse_with_imports, parse_with_spans};

use crate::codegen::{Capabilities, Compiler};

#[derive(Debug, Clone)]
enum JsonVal {
    Null,
    Bool,
    Num(i64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(Vec<(String, JsonVal)>),
}

impl JsonVal {
    fn get(&self, key: &str) -> Option<&JsonVal> {
        match self {
            JsonVal::Obj(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            JsonVal::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_arr(&self) -> Option<&[JsonVal]> {
        match self {
            JsonVal::Arr(items) => Some(items.as_slice()),
            _ => None,
        }
    }

    fn as_usize(&self) -> Option<usize> {
        match self {
            JsonVal::Num(n) if *n >= 0 => Some(*n as usize),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn parse_val(&mut self) -> Result<JsonVal, ()> {
        self.parse_val_depth(0)
    }

    fn parse_val_depth(&mut self, depth: usize) -> Result<JsonVal, ()> {
        if depth > 512 {
            return Err(());
        }
        self.skip_ws();
        if self.pos >= self.bytes.len() {
            return Err(());
        }
        match self.bytes[self.pos] {
            b'{' => self.parse_obj_depth(depth + 1),
            b'[' => self.parse_arr_depth(depth + 1),
            b'"' => self.parse_str().map(JsonVal::Str),
            b't' if self.bytes[self.pos..].starts_with(b"true") => {
                self.pos += 4;
                Ok(JsonVal::Bool)
            }
            b'f' if self.bytes[self.pos..].starts_with(b"false") => {
                self.pos += 5;
                Ok(JsonVal::Bool)
            }
            b'n' if self.bytes[self.pos..].starts_with(b"null") => {
                self.pos += 4;
                Ok(JsonVal::Null)
            }
            b'-' | b'0'..=b'9' => self.parse_num(),
            _ => Err(()),
        }
    }

    fn parse_num(&mut self) -> Result<JsonVal, ()> {
        let start = self.pos;
        if self.bytes[self.pos] == b'-' {
            self.pos += 1;
        }
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'.' {
            self.pos += 1;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| ())?;
        let n = s.parse::<i64>().unwrap_or(0);
        Ok(JsonVal::Num(n))
    }

    fn parse_str(&mut self) -> Result<String, ()> {
        if self.bytes[self.pos] != b'"' {
            return Err(());
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    if self.pos >= self.bytes.len() {
                        return Err(());
                    }
                    let esc = self.bytes[self.pos];
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' if self.pos + 4 <= self.bytes.len() => {
                            let hex = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
                                .map_err(|_| ())?;
                            self.pos += 4;
                            if let Ok(cp) = u32::from_str_radix(hex, 16) {
                                if let Some(ch) = char::from_u32(cp) {
                                    out.push(ch);
                                }
                            }
                        }
                        other => out.push(other as char),
                    }
                }
                _ => {
                    let start = self.pos - 1;
                    while self.pos < self.bytes.len()
                        && self.bytes[self.pos] != b'"'
                        && self.bytes[self.pos] != b'\\'
                    {
                        self.pos += 1;
                    }
                    let chunk =
                        std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| ())?;
                    out.push_str(chunk);
                }
            }
        }
        Err(())
    }

    fn parse_arr_depth(&mut self, depth: usize) -> Result<JsonVal, ()> {
        self.pos += 1;
        let mut items = Vec::new();
        loop {
            self.skip_ws();
            if self.pos >= self.bytes.len() {
                return Err(());
            }
            if self.bytes[self.pos] == b']' {
                self.pos += 1;
                return Ok(JsonVal::Arr(items));
            }
            items.push(self.parse_val_depth(depth)?);
            self.skip_ws();
            if self.pos < self.bytes.len() && self.bytes[self.pos] == b',' {
                self.pos += 1;
            }
        }
    }

    fn parse_obj_depth(&mut self, depth: usize) -> Result<JsonVal, ()> {
        self.pos += 1;
        let mut entries = Vec::new();
        loop {
            self.skip_ws();
            if self.pos >= self.bytes.len() {
                return Err(());
            }
            if self.bytes[self.pos] == b'}' {
                self.pos += 1;
                return Ok(JsonVal::Obj(entries));
            }
            let key = self.parse_str()?;
            self.skip_ws();
            if self.pos >= self.bytes.len() || self.bytes[self.pos] != b':' {
                return Err(());
            }
            self.pos += 1;
            let val = self.parse_val_depth(depth)?;
            entries.push((key, val));
            self.skip_ws();
            if self.pos < self.bytes.len() && self.bytes[self.pos] == b',' {
                self.pos += 1;
            }
        }
    }
}

use crate::json_escape;

fn format_id(id: Option<&JsonVal>) -> String {
    match id {
        Some(JsonVal::Num(n)) => n.to_string(),
        Some(JsonVal::Str(s)) => format!("\"{}\"", json_escape(s)),
        _ => "null".to_string(),
    }
}

fn write_lsp_message(out: &mut impl Write, json: &str) -> io::Result<()> {
    write!(out, "Content-Length: {}\r\n\r\n{}", json.len(), json)?;
    out.flush()
}

const MAX_LSP_MESSAGE_BYTES: usize = 16 * 1024 * 1024;

fn read_lsp_message(reader: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut content_length: Option<usize> = None;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((hname, rest)) = trimmed.split_once(':') {
            if hname.trim().eq_ignore_ascii_case("Content-Length") {
                if let Ok(len) = rest.trim().parse::<usize>() {
                    if len > MAX_LSP_MESSAGE_BYTES {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "LSP Content-Length exceeds 16 MiB limit",
                        ));
                    }
                    content_length = Some(len);
                }
            }
        }
    }
    let Some(len) = content_length else {
        return Ok(None);
    };
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
}

fn strip_loc(msg: &str) -> (usize, usize, &str) {
    let mut parts = msg.splitn(3, ':');
    if let (Some(l), Some(c), Some(rest)) = (parts.next(), parts.next(), parts.next()) {
        if let (Ok(line), Ok(col)) = (l.trim().parse::<usize>(), c.trim().parse::<usize>()) {
            return (
                line.saturating_sub(1),
                col.saturating_sub(1),
                rest.trim_start(),
            );
        }
    }
    (0, 0, msg)
}

fn uri_base_dir(uri: &str) -> Option<std::path::PathBuf> {
    let raw = uri.strip_prefix("file:///")?;
    let path_str = if cfg!(windows) {
        raw.replace('/', "\\")
    } else {
        format!("/{}", raw)
    };
    let p = std::path::Path::new(&path_str);
    p.parent().map(|d| d.to_path_buf())
}

fn parse_for_uri(
    uri: &str,
    text: &str,
) -> Result<
    (
        llir_syntax::ast::Program,
        Vec<llir_syntax::parser::SpanNode>,
    ),
    llir_syntax::parser::ParseError,
> {
    if let Some(base) = uri_base_dir(uri) {
        if base.exists() {
            return parse_with_imports(text, Some(&base));
        }
    }
    parse_with_spans(text)
}

fn publish_diagnostics(out: &mut impl Write, uri: &str, text: &str) -> io::Result<()> {
    let mut diag_json = String::new();
    match parse_for_uri(uri, text) {
        Ok((program, spans)) => {
            if let Err(err) =
                Compiler::emit_thin_c_with_caps(&program, Some(&spans), Capabilities::all())
            {
                let err_str = err.to_string();
                let (line, ch, msg) = strip_loc(&err_str);
                diag_json = format!(
                    "{{\"range\":{{\"start\":{{\"line\":{},\"character\":{}}},\"end\":{{\"line\":{},\"character\":{}}}}},\"severity\":1,\"source\":\"llirc\",\"message\":\"{}\"}}",
                    line,
                    ch,
                    line,
                    ch + 1,
                    json_escape(msg)
                );
            }
        }
        Err(err) => {
            let err_str = err.to_string();
            let (line, ch, msg) = strip_loc(&err_str);
            diag_json = format!(
                "{{\"range\":{{\"start\":{{\"line\":{},\"character\":{}}},\"end\":{{\"line\":{},\"character\":{}}}}},\"severity\":1,\"source\":\"llirc\",\"message\":\"{}\"}}",
                line,
                ch,
                line,
                ch + 1,
                json_escape(msg)
            );
        }
    }
    let note = format!(
        "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{{\"uri\":\"{}\",\"diagnostics\":[{}]}}}}",
        json_escape(uri),
        diag_json
    );
    write_lsp_message(out, &note)
}

fn clear_diagnostics(out: &mut impl Write, uri: &str) -> io::Result<()> {
    let note = format!(
        "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{{\"uri\":\"{}\",\"diagnostics\":[]}}}}",
        json_escape(uri)
    );
    write_lsp_message(out, &note)
}

fn collect_symbols(text: &str) -> String {
    let Ok((program, spans)) = parse_with_spans(text) else {
        return "[]".to_string();
    };
    let mut items = Vec::new();
    for (idx, expr) in program.exprs.iter().enumerate() {
        let Expr::List(parts) = expr else {
            continue;
        };
        let (kind, sym_name) = match (parts.first(), parts.get(1)) {
            (Some(Expr::Atom(Opcode::Fn)), Some(Expr::Ident(name))) => (12, name),
            (Some(Expr::Atom(Opcode::Struct)), Some(Expr::Ident(name))) => (23, name),
            _ => continue,
        };
        let sp = spans.get(idx).map(|s| s.span());
        let line = sp.map(|s| s.line.saturating_sub(1)).unwrap_or(0);
        let col = sp.map(|s| s.col.saturating_sub(1)).unwrap_or(0);
        items.push(format!(
            "{{\"name\":\"{}\",\"kind\":{},\"range\":{{\"start\":{{\"line\":{},\"character\":{}}},\"end\":{{\"line\":{},\"character\":{}}}}},\"selectionRange\":{{\"start\":{{\"line\":{},\"character\":{}}},\"end\":{{\"line\":{},\"character\":{}}}}}}}",
            json_escape(sym_name),
            kind,
            line,
            col,
            line,
            col + 1,
            line,
            col,
            line,
            col + 1
        ));
    }
    format!("[{}]", items.join(","))
}

struct SymbolDef {
    name: String,
    kind: u8,
    signature: String,
    line: usize,
    col: usize,
}

fn extract_symbol_defs(text: &str) -> Vec<SymbolDef> {
    let Ok((program, spans)) = parse_with_spans(text) else {
        return Vec::new();
    };
    let mut defs = Vec::new();
    for (idx, expr) in program.exprs.iter().enumerate() {
        let Expr::List(parts) = expr else {
            continue;
        };
        let sp = spans.get(idx).map(|s| s.span());
        let line = sp.map(|s| s.line.saturating_sub(1)).unwrap_or(0);
        let col = sp.map(|s| s.col.saturating_sub(1)).unwrap_or(0);
        match (parts.first(), parts.get(1)) {
            (Some(Expr::Atom(Opcode::Fn)), Some(Expr::Ident(name))) => {
                let params = match parts.get(2) {
                    Some(Expr::List(p_list)) => p_list
                        .iter()
                        .filter_map(|p| match p {
                            Expr::Ident(s) => Some(s.as_str()),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                        .join(" "),
                    _ => String::new(),
                };
                defs.push(SymbolDef {
                    name: name.clone(),
                    kind: 3,
                    signature: format!("(Fn {} ({}))", name, params),
                    line,
                    col,
                });
            }
            (Some(Expr::Atom(Opcode::Struct)), Some(Expr::Ident(name))) => {
                defs.push(SymbolDef {
                    name: name.clone(),
                    kind: 22,
                    signature: format!("(Struct {})", name),
                    line,
                    col,
                });
            }
            _ => {}
        }
    }
    defs
}

fn word_at_position(text: &str, line: usize, character: usize) -> Option<String> {
    let target_line = text.lines().nth(line)?;
    let chars: Vec<char> = target_line.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let idx = character.min(chars.len().saturating_sub(1));
    let is_word = |c: char| !c.is_whitespace() && !matches!(c, '(' | ')' | '"' | ';');
    let mut pos = idx;
    if !is_word(chars[pos]) && pos > 0 && is_word(chars[pos - 1]) {
        pos -= 1;
    }
    if !is_word(chars[pos]) {
        return None;
    }
    let mut start = pos;
    while start > 0 && is_word(chars[start - 1]) {
        start -= 1;
    }
    let mut end = pos + 1;
    while end < chars.len() && is_word(chars[end]) {
        end += 1;
    }
    Some(chars[start..end].iter().collect())
}

fn builtin_hover_doc(word: &str) -> Option<&'static str> {
    match word {
        "Fn" => Some("(Fn name (params...) body...) — Define a function"),
        "Struct" => Some("(Struct Name (field Type)...) — Define a typed struct"),
        "Set" => Some("(Set var expr) — Bind or update a variable"),
        "If" => Some("(If cond then_expr [else_expr]) — Conditional branch"),
        "Do" => Some("(Do expr...) — Sequential block"),
        "Ret" => Some("(Ret expr) — Return from current function or program"),
        "Call" => Some("(Call fn_name args...) — Call an LLIR function"),
        "Import" => Some("(Import \"path.llir\") — Include another LLIR source or std/ module"),
        "Serve" => Some("(Serve host port (Route ...)...) — Start event-driven HTTP server"),
        "Route" => Some("(Route method path handler...) — Register HTTP route"),
        "Resp" => Some("(Resp status content_type body) — Send HTTP response"),
        "RespHeader" => Some("(RespHeader name value) — Add a validated response header; repeat for separate fields such as Set-Cookie"),
        "Http" => Some("(Http method url headers body) — Perform HTTP client request"),
        "SQL" => Some("(SQL db_path query params...) — Query SQLite rows as JSON"),
        "SQLExec" => Some("(SQLExec db_path stmt params...) — Execute SQLite statement"),
        "P" => Some("(P expr...) — Print values to stdout"),
        _ => None,
    }
}

fn build_hover_result(text: &str, line: usize, character: usize) -> String {
    let Some(word) = word_at_position(text, line, character) else {
        return "null".to_string();
    };
    let defs = extract_symbol_defs(text);
    if let Some(def) = defs.iter().find(|d| d.name == word) {
        return format!(
            "{{\"contents\":{{\"kind\":\"markdown\",\"value\":\"```llir\\n{}\\n```\"}}}}",
            json_escape(&def.signature)
        );
    }
    if let Some(doc) = builtin_hover_doc(&word) {
        return format!(
            "{{\"contents\":{{\"kind\":\"markdown\",\"value\":\"```llir\\n{}\\n```\"}}}}",
            json_escape(doc)
        );
    }
    "null".to_string()
}

fn build_definition_result(uri: &str, text: &str, line: usize, character: usize) -> String {
    let Some(word) = word_at_position(text, line, character) else {
        return "null".to_string();
    };
    let defs = extract_symbol_defs(text);
    let Some(def) = defs.iter().find(|d| d.name == word) else {
        return "null".to_string();
    };
    format!(
        "{{\"uri\":\"{}\",\"range\":{{\"start\":{{\"line\":{},\"character\":{}}},\"end\":{{\"line\":{},\"character\":{}}}}}}}",
        json_escape(uri),
        def.line,
        def.col,
        def.line,
        def.col + 1
    )
}

fn build_completion_result(text: &str) -> String {
    let mut items = Vec::new();
    for def in extract_symbol_defs(text) {
        items.push(format!(
            "{{\"label\":\"{}\",\"kind\":{},\"detail\":\"{}\"}}",
            json_escape(&def.name),
            def.kind,
            json_escape(&def.signature)
        ));
    }
    const OPCODES: &[&str] = &[
        "Fn",
        "Struct",
        "New",
        "Field",
        "Set",
        "If",
        "Do",
        "While",
        "For",
        "Each",
        "Loop",
        "Ret",
        "Call",
        "Import",
        "P",
        "Cat",
        "Len",
        "JEnc",
        "JDec",
        "JGet",
        "M",
        "V",
        "Serve",
        "Route",
        "Resp",
        "RespHeader",
        "Http",
        "SQL",
        "SQLExec",
        "Ok",
        "Fail",
        "IsOk",
        "ResultValue",
        "ResultError",
        "Try",
        "UnwrapOr",
        "Shared",
        "Share",
        "Weak",
        "Upgrade",
        "SharedGet",
        "Drop",
        "MutexNew",
        "MutexLock",
        "MutexUnlock",
        "MutexDrop",
        "ChanNew",
        "ChanSend",
        "ChanRecv",
        "ChanClose",
        "ChanDrop",
        "WaitTasks",
        "FFIOpen",
        "FFISym",
        "FFICall0",
        "FFICall1",
        "FFICall2",
        "FFIClose",
        "SdlOpen",
        "SdlPollQuit",
        "SdlClear",
        "SdlRect",
        "SdlPresent",
        "SdlClose",
        "SdlText",
        "SdlSetVsync",
        "SdlMouseX",
        "SdlMouseY",
        "SdlMouseDown",
        "SdlWheel",
        "SdlEdit",
        "SdlKeyDown",
    ];
    for op in OPCODES {
        items.push(format!("{{\"label\":\"{}\",\"kind\":14}}", op));
    }
    const STD_MODULES: &[&str] = &[
        "std/test.llir",
        "std/cli.llir",
        "std/json.llir",
        "std/http.llir",
        "std/sqlite.llir",
        "std/fs.llir",
        "std/env.llir",
        "std/result.llir",
        "std/http_client.llir",
        "std/path.llir",
        "std/strings.llir",
        "std/log.llir",
        "std/crypto.llir",
        "std/discord.llir",
        "std/net.llir",
        "std/sync.llir",
        "std/channel.llir",
        "std/task.llir",
        "std/ffi.llir",
        "std/ui_sdl3.llir",
        "std/web/cookie.llir",
        "std/web/form.llir",
        "std/web/html.llir",
        "std/web/http.llir",
        "std/web/security.llir",
        "std/web/static.llir",
        "std/ui.llir",
    ];
    for m in STD_MODULES {
        items.push(format!(
            "{{\"label\":\"{}\",\"kind\":9,\"detail\":\"LLIR standard library module\"}}",
            m
        ));
    }
    format!("[{}]", items.join(","))
}

pub fn run_lsp_stdio() -> i32 {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = io::BufWriter::new(stdout.lock());
    let mut docs: HashMap<String, String> = HashMap::new();
    let mut shutdown_requested = false;

    while let Ok(Some(raw)) = read_lsp_message(&mut reader) {
        let Ok(msg) = JsonParser::new(&raw).parse_val() else {
            continue;
        };
        let method = msg.get("method").and_then(JsonVal::as_str).unwrap_or("");
        let id = msg.get("id");
        let params = msg.get("params");

        match method {
            "initialize" => {
                let resp = format!(
                    "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{{\"capabilities\":{{\"textDocumentSync\":1,\"documentFormattingProvider\":true,\"documentSymbolProvider\":true,\"hoverProvider\":true,\"definitionProvider\":true,\"completionProvider\":{{\"triggerCharacters\":[\"(\",\" \"]}}}},\"serverInfo\":{{\"name\":\"llirc-lsp\",\"version\":\"{}\"}}}}}}",
                    format_id(id),
                    env!("CARGO_PKG_VERSION")
                );
                if write_lsp_message(&mut writer, &resp).is_err() {
                    return 1;
                }
            }
            "textDocument/didOpen" => {
                if let Some(td) = params.and_then(|p| p.get("textDocument")) {
                    if let (Some(uri), Some(text)) = (
                        td.get("uri").and_then(JsonVal::as_str),
                        td.get("text").and_then(JsonVal::as_str),
                    ) {
                        let text_owned = text.to_string();
                        docs.insert(uri.to_string(), text_owned.clone());
                        let _ = publish_diagnostics(&mut writer, uri, &text_owned);
                    }
                }
            }
            "textDocument/didChange" => {
                if let Some(p) = params {
                    if let (Some(uri), Some(changes)) = (
                        p.get("textDocument")
                            .and_then(|td| td.get("uri"))
                            .and_then(JsonVal::as_str),
                        p.get("contentChanges").and_then(JsonVal::as_arr),
                    ) {
                        if let Some(text) = changes
                            .last()
                            .and_then(|c| c.get("text"))
                            .and_then(JsonVal::as_str)
                        {
                            let text_owned = text.to_string();
                            docs.insert(uri.to_string(), text_owned.clone());
                            let _ = publish_diagnostics(&mut writer, uri, &text_owned);
                        }
                    }
                }
            }
            "textDocument/didClose" => {
                if let Some(uri) = params
                    .and_then(|p| p.get("textDocument"))
                    .and_then(|td| td.get("uri"))
                    .and_then(JsonVal::as_str)
                {
                    docs.remove(uri);
                    let _ = clear_diagnostics(&mut writer, uri);
                }
            }
            "textDocument/formatting" => {
                let uri = params
                    .and_then(|p| p.get("textDocument"))
                    .and_then(|td| td.get("uri"))
                    .and_then(JsonVal::as_str)
                    .unwrap_or("");
                let result_json = if let Some(text) = docs.get(uri) {
                    if let Ok(formatted) = format_source(text) {
                        let line_count = text.lines().count() + usize::from(text.ends_with('\n'));
                        format!(
                            "[{{\"range\":{{\"start\":{{\"line\":0,\"character\":0}},\"end\":{{\"line\":{},\"character\":0}}}},\"newText\":\"{}\"}}]",
                            line_count,
                            json_escape(&formatted)
                        )
                    } else {
                        "[]".to_string()
                    }
                } else {
                    "[]".to_string()
                };
                let resp = format!(
                    "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}",
                    format_id(id),
                    result_json
                );
                if write_lsp_message(&mut writer, &resp).is_err() {
                    return 1;
                }
            }
            "textDocument/documentSymbol" => {
                let uri = params
                    .and_then(|p| p.get("textDocument"))
                    .and_then(|td| td.get("uri"))
                    .and_then(JsonVal::as_str)
                    .unwrap_or("");
                let result_json = docs
                    .get(uri)
                    .map(|t| collect_symbols(t))
                    .unwrap_or_else(|| "[]".to_string());
                let resp = format!(
                    "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}",
                    format_id(id),
                    result_json
                );
                if write_lsp_message(&mut writer, &resp).is_err() {
                    return 1;
                }
            }
            "textDocument/hover" => {
                let uri = params
                    .and_then(|p| p.get("textDocument"))
                    .and_then(|td| td.get("uri"))
                    .and_then(JsonVal::as_str)
                    .unwrap_or("");
                let line = params
                    .and_then(|p| p.get("position"))
                    .and_then(|pos| pos.get("line"))
                    .and_then(JsonVal::as_usize)
                    .unwrap_or(0);
                let ch = params
                    .and_then(|p| p.get("position"))
                    .and_then(|pos| pos.get("character"))
                    .and_then(JsonVal::as_usize)
                    .unwrap_or(0);
                let result_json = docs
                    .get(uri)
                    .map(|t| build_hover_result(t, line, ch))
                    .unwrap_or_else(|| "null".to_string());
                let resp = format!(
                    "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}",
                    format_id(id),
                    result_json
                );
                if write_lsp_message(&mut writer, &resp).is_err() {
                    return 1;
                }
            }
            "textDocument/definition" => {
                let uri = params
                    .and_then(|p| p.get("textDocument"))
                    .and_then(|td| td.get("uri"))
                    .and_then(JsonVal::as_str)
                    .unwrap_or("");
                let line = params
                    .and_then(|p| p.get("position"))
                    .and_then(|pos| pos.get("line"))
                    .and_then(JsonVal::as_usize)
                    .unwrap_or(0);
                let ch = params
                    .and_then(|p| p.get("position"))
                    .and_then(|pos| pos.get("character"))
                    .and_then(JsonVal::as_usize)
                    .unwrap_or(0);
                let result_json = docs
                    .get(uri)
                    .map(|t| build_definition_result(uri, t, line, ch))
                    .unwrap_or_else(|| "null".to_string());
                let resp = format!(
                    "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}",
                    format_id(id),
                    result_json
                );
                if write_lsp_message(&mut writer, &resp).is_err() {
                    return 1;
                }
            }
            "textDocument/completion" => {
                let uri = params
                    .and_then(|p| p.get("textDocument"))
                    .and_then(|td| td.get("uri"))
                    .and_then(JsonVal::as_str)
                    .unwrap_or("");
                let result_json = docs
                    .get(uri)
                    .map(|t| build_completion_result(t))
                    .unwrap_or_else(|| build_completion_result(""));
                let resp = format!(
                    "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}",
                    format_id(id),
                    result_json
                );
                if write_lsp_message(&mut writer, &resp).is_err() {
                    return 1;
                }
            }
            "shutdown" => {
                shutdown_requested = true;
                let resp = format!(
                    "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":null}}",
                    format_id(id)
                );
                if write_lsp_message(&mut writer, &resp).is_err() {
                    return 1;
                }
            }
            "exit" => {
                return if shutdown_requested { 0 } else { 1 };
            }
            _ => {
                if id.is_some() {
                    let resp = format!(
                        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":null}}",
                        format_id(id)
                    );
                    let _ = write_lsp_message(&mut writer, &resp);
                }
            }
        }
    }

    0
}
