use std::fmt::Write as _;

const MAX_LINE_WIDTH: usize = 88;
const INDENT_WIDTH: usize = 4;
const MAX_FORMAT_SOURCE_BYTES: usize = 16 * 1024 * 1024;
const MAX_FORMAT_TOKENS: usize = 262_144;

#[derive(Debug, Clone)]
enum Node {
    Atom(String),
    Comment(String),
    List(Vec<Node>),
}

#[derive(Debug, Clone)]
enum RawToken {
    LParen,
    RParen,
    Atom(String),
    Comment(String),
}

fn tokenize_lossless(input: &str) -> Result<Vec<(RawToken, usize, usize)>, String> {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut tokens = Vec::new();
    let mut chars = input.char_indices().peekable();
    let mut line: usize = 1;
    let mut col: usize = 1;

    while let Some(&(idx, ch)) = chars.peek() {
        match ch {
            ' ' | '\t' | '\r' => {
                chars.next();
                col += 1;
            }
            '\n' => {
                chars.next();
                line += 1;
                col = 1;
            }
            ';' => {
                let start_line = line;
                let start_col = col;
                let mut end_idx = idx;
                while let Some(&(c_idx, c)) = chars.peek() {
                    if c == '\n' {
                        break;
                    }
                    chars.next();
                    end_idx = c_idx + c.len_utf8();
                    col += 1;
                }
                let text = input[idx..end_idx].trim_end_matches('\r').to_string();
                tokens.push((RawToken::Comment(text), start_line, start_col));
            }
            '(' => {
                tokens.push((RawToken::LParen, line, col));
                chars.next();
                col += 1;
            }
            ')' => {
                tokens.push((RawToken::RParen, line, col));
                chars.next();
                col += 1;
            }
            '"' => {
                let start_line = line;
                let start_col = col;
                chars.next();
                col += 1;
                let mut end_idx = idx + 1;
                let mut closed = false;
                let mut escaped = false;
                while let Some(&(c_idx, c)) = chars.peek() {
                    chars.next();
                    end_idx = c_idx + c.len_utf8();
                    if c == '\n' {
                        line += 1;
                        col = 1;
                    } else {
                        col += 1;
                    }
                    if escaped {
                        escaped = false;
                    } else if c == '\\' {
                        escaped = true;
                    } else if c == '"' {
                        closed = true;
                        break;
                    }
                }
                if !closed {
                    return Err(format!(
                        "{start_line}:{start_col}: Unterminated string literal"
                    ));
                }
                tokens.push((
                    RawToken::Atom(input[idx..end_idx].to_string()),
                    start_line,
                    start_col,
                ));
            }
            _ => {
                let start_line = line;
                let start_col = col;
                let mut end_idx = idx;
                while let Some(&(c_idx, c)) = chars.peek() {
                    if matches!(c, ' ' | '\t' | '\r' | '\n' | '(' | ')' | ';' | '"') {
                        break;
                    }
                    chars.next();
                    end_idx = c_idx + c.len_utf8();
                    col += 1;
                }
                tokens.push((
                    RawToken::Atom(input[idx..end_idx].to_string()),
                    start_line,
                    start_col,
                ));
            }
        }
    }

    Ok(tokens)
}

fn parse_nodes(
    tokens: &[(RawToken, usize, usize)],
    pos: &mut usize,
    depth: usize,
) -> Result<Vec<Node>, String> {
    if depth > 512 {
        return Err("1:1: Maximum nesting depth (512) exceeded".to_string());
    }
    let mut nodes = Vec::new();
    while *pos < tokens.len() {
        match &tokens[*pos].0 {
            RawToken::RParen => {
                if depth == 0 {
                    let (_, line, col) = tokens[*pos];
                    return Err(format!("{line}:{col}: Unexpected ')'"));
                }
                return Ok(nodes);
            }
            RawToken::LParen => {
                let (_, line, col) = tokens[*pos];
                *pos += 1;
                let children = parse_nodes(tokens, pos, depth + 1)?;
                if *pos >= tokens.len() {
                    return Err(format!("{line}:{col}: Unterminated '('"));
                }
                match tokens[*pos].0 {
                    RawToken::RParen => *pos += 1,
                    _ => return Err(format!("{line}:{col}: Expected ')'")),
                }
                nodes.push(Node::List(children));
            }
            RawToken::Atom(s) => {
                nodes.push(Node::Atom(s.clone()));
                *pos += 1;
            }
            RawToken::Comment(c) => {
                nodes.push(Node::Comment(c.clone()));
                *pos += 1;
            }
        }
    }
    Ok(nodes)
}

fn has_comments(nodes: &[Node]) -> bool {
    nodes.iter().any(|n| match n {
        Node::Comment(_) => true,
        Node::List(inner) => has_comments(inner),
        Node::Atom(_) => false,
    })
}

fn try_format_flat(node: &Node, max_len: usize) -> Option<String> {
    match node {
        Node::Atom(s) => Some(s.clone()),
        Node::Comment(_) => None,
        Node::List(children) => {
            if has_comments(children) {
                return None;
            }
            let mut out = String::from("(");
            for (idx, child) in children.iter().enumerate() {
                if idx > 0 {
                    out.push(' ');
                }
                let part = try_format_flat(child, max_len)?;
                out.push_str(&part);
                if out.len() + 1 > max_len {
                    return None;
                }
            }
            out.push(')');
            Some(out)
        }
    }
}

fn header_count(children: &[Node]) -> usize {
    let Some(Node::Atom(head)) = children.first() else {
        return 1;
    };
    match head.as_str() {
        "Fn" => 3.min(children.len()),
        "If" | "While" | "Each" | "Serve" | "Struct" => 2.min(children.len()),
        "Route" => 3.min(children.len()),
        "For" => 4.min(children.len()),
        _ => 1,
    }
}

fn force_multiline_block(children: &[Node]) -> bool {
    let Some(Node::Atom(head)) = children.first() else {
        return false;
    };
    match head.as_str() {
        "Fn" | "Do" | "Loop" | "Serve" | "Struct" => children.len() > 2,
        "While" | "Each" | "Route" => children.len() > 3,
        "For" => children.len() > 5,
        _ => false,
    }
}

fn format_node(node: &Node, indent: usize, out: &mut String) {
    match node {
        Node::Atom(s) => out.push_str(s),
        Node::Comment(c) => out.push_str(c),
        Node::List(children) => {
            if children.is_empty() {
                out.push_str("()");
                return;
            }
            if !force_multiline_block(children) {
                if let Some(flat) = try_format_flat(node, MAX_LINE_WIDTH.saturating_sub(indent)) {
                    out.push_str(&flat);
                    return;
                }
            }

            let hdr = header_count(children);
            let child_indent = indent + INDENT_WIDTH;
            out.push('(');
            for (i, child) in children.iter().take(hdr).enumerate() {
                if i > 0 {
                    if matches!(children[i - 1], Node::Comment(_)) {
                        out.push('\n');
                        for _ in 0..child_indent {
                            out.push(' ');
                        }
                    } else {
                        out.push(' ');
                    }
                }
                if let Some(flat) = try_format_flat(child, MAX_LINE_WIDTH) {
                    out.push_str(&flat);
                } else {
                    format_node(child, child_indent, out);
                }
            }

            for child in children.iter().skip(hdr) {
                out.push('\n');
                for _ in 0..child_indent {
                    out.push(' ');
                }
                format_node(child, child_indent, out);
            }
            out.push(')');
        }
    }
}

/// Format an LLIR source string into canonical 4-space indented form.
pub fn format_source(input: &str) -> Result<String, String> {
    if input.len() > MAX_FORMAT_SOURCE_BYTES {
        return Err("1:1: Source exceeds 16 MiB limit".to_string());
    }
    let tokens = tokenize_lossless(input)?;
    if tokens.len() > MAX_FORMAT_TOKENS {
        return Err(format!(
            "1:1: Token count exceeds limit ({MAX_FORMAT_TOKENS})"
        ));
    }
    let mut pos = 0;
    let nodes = parse_nodes(&tokens, &mut pos, 0)?;

    let mut out = String::new();
    for (idx, node) in nodes.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
            if let Node::List(children) = node {
                if matches!(children.first(), Some(Node::Atom(h)) if h == "Fn" || h == "Struct") {
                    out.push('\n');
                }
            }
        }
        format_node(node, 0, &mut out);
    }
    if !out.is_empty() {
        let _ = writeln!(out);
    }
    Ok(out)
}
