use crate::formatter::format_source;
use crate::parser::parse;
use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
enum SNode {
    Atom(String),
    Comment(String),
    List(Vec<SNode>),
}

#[derive(Debug, Clone, PartialEq)]
enum STok {
    LParen,
    RParen,
    Atom(String),
    Comment(String),
}

fn tokenize_llir_lossless(input: &str) -> Result<Vec<STok>, String> {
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
                tokens.push(STok::Comment(text));
            }
            '(' => {
                tokens.push(STok::LParen);
                chars.next();
                col += 1;
            }
            ')' => {
                tokens.push(STok::RParen);
                chars.next();
                col += 1;
            }
            '"' => {
                let start_line = line;
                let start_col = col;
                chars.next();
                col += 1;
                let mut escaped = false;
                let mut closed = false;
                let mut end_idx = idx + 1;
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
                        continue;
                    }
                    if c == '\\' {
                        escaped = true;
                        continue;
                    }
                    if c == '"' {
                        closed = true;
                        break;
                    }
                }
                if !closed {
                    return Err(format!(
                        "{start_line}:{start_col}: Unterminated string literal"
                    ));
                }
                tokens.push(STok::Atom(input[idx..end_idx].to_string()));
            }
            _ => {
                let mut end_idx = idx;
                while let Some(&(c_idx, c)) = chars.peek() {
                    if c.is_whitespace() || c == '(' || c == ')' || c == ';' || c == '"' {
                        break;
                    }
                    chars.next();
                    end_idx = c_idx + c.len_utf8();
                    col += 1;
                }
                tokens.push(STok::Atom(input[idx..end_idx].to_string()));
            }
        }
    }
    Ok(tokens)
}

fn parse_llir_cst(input: &str) -> Result<Vec<SNode>, String> {
    let tokens = tokenize_llir_lossless(input)?;
    let mut stack: Vec<Vec<SNode>> = vec![Vec::new()];
    for tok in tokens {
        match tok {
            STok::LParen => stack.push(Vec::new()),
            STok::RParen => {
                if stack.len() <= 1 {
                    return Err("Unexpected ')' in LLIR source".into());
                }
                let list = stack.pop().unwrap();
                stack.last_mut().unwrap().push(SNode::List(list));
            }
            STok::Atom(a) => stack.last_mut().unwrap().push(SNode::Atom(a)),
            STok::Comment(c) => stack.last_mut().unwrap().push(SNode::Comment(c)),
        }
    }
    if stack.len() != 1 {
        return Err("Unclosed '(' in LLIR source".into());
    }
    Ok(stack.pop().unwrap())
}

fn strip_comment_prefix(raw: &str) -> &str {
    let s = raw.trim_start_matches(';');
    s.strip_prefix(' ').unwrap_or(s)
}

fn is_valid_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn binop_llir_to_llh(op: &str) -> Option<(&'static str, u8)> {
    match op {
        "Or" => Some(("||", 1)),
        "And" => Some(("&&", 2)),
        "==" => Some(("==", 3)),
        "!=" => Some(("!=", 3)),
        "<" => Some(("<", 4)),
        "<=" => Some(("<=", 4)),
        ">" => Some((">", 4)),
        ">=" => Some((">=", 4)),
        "+" => Some(("+", 5)),
        "-" => Some(("-", 5)),
        "*" => Some(("*", 6)),
        "/" => Some(("/", 6)),
        "%" => Some(("%", 6)),
        _ => None,
    }
}

fn emit_llh_expr(node: &SNode, out: &mut String, parent_prec: u8) -> Result<(), String> {
    match node {
        SNode::Atom(a) => {
            out.push_str(a);
            Ok(())
        }
        SNode::Comment(c) => {
            let _ = writeln!(out, "// {}", strip_comment_prefix(c));
            Ok(())
        }
        SNode::List(items) => {
            let Some(SNode::Atom(op)) = items.first() else {
                return Err("Expected operator/head atom in LLIR list".into());
            };
            if op == "Not" && items.len() == 2 {
                let need_paren = parent_prec > 7;
                if need_paren {
                    out.push('(');
                }
                out.push('!');
                emit_llh_expr(&items[1], out, 7)?;
                if need_paren {
                    out.push(')');
                }
                return Ok(());
            }
            if items.len() == 3 {
                if let Some((sym, prec)) = binop_llir_to_llh(op) {
                    let need_paren = prec < parent_prec;
                    if need_paren {
                        out.push('(');
                    }
                    emit_llh_expr(&items[1], out, prec)?;
                    let _ = write!(out, " {sym} ");
                    emit_llh_expr(&items[2], out, prec + 1)?;
                    if need_paren {
                        out.push(')');
                    }
                    return Ok(());
                }
            }
            if op == "V" {
                out.push('[');
                for (i, elem) in items[1..].iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    emit_llh_expr(elem, out, 0)?;
                }
                out.push(']');
                return Ok(());
            }
            if op == "M" && (items.len() - 1) % 2 == 0 {
                out.push('{');
                for (i, pair) in items[1..].as_chunks::<2>().0.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    emit_llh_expr(&pair[0], out, 0)?;
                    out.push_str(": ");
                    emit_llh_expr(&pair[1], out, 0)?;
                }
                out.push('}');
                return Ok(());
            }
            if op == "Call" && items.len() >= 2 {
                if let SNode::Atom(fname) = &items[1] {
                    if is_valid_ident(fname) {
                        out.push_str(fname);
                        out.push('(');
                        for (i, arg) in items[2..].iter().enumerate() {
                            if i > 0 {
                                out.push_str(", ");
                            }
                            emit_llh_expr(arg, out, 0)?;
                        }
                        out.push(')');
                        return Ok(());
                    }
                }
            }
            out.push('@');
            out.push_str(op);
            out.push('(');
            for (i, arg) in items[1..].iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                emit_llh_expr(arg, out, 0)?;
            }
            out.push(')');
            Ok(())
        }
    }
}

fn emit_llh_block(
    items: &[SNode],
    out: &mut String,
    indent: usize,
    bound: &mut HashSet<String>,
) -> Result<(), String> {
    if items.len() == 1 {
        if let SNode::List(do_items) = &items[0] {
            if matches!(do_items.first(), Some(SNode::Atom(h)) if h == "Do") {
                for sub in &do_items[1..] {
                    emit_llh_stmt(sub, out, indent, bound)?;
                }
                return Ok(());
            }
        }
    }
    for sub in items {
        emit_llh_stmt(sub, out, indent, bound)?;
    }
    Ok(())
}

fn emit_llh_stmt(
    node: &SNode,
    out: &mut String,
    indent: usize,
    bound: &mut HashSet<String>,
) -> Result<(), String> {
    let pad = " ".repeat(indent);
    match node {
        SNode::Comment(c) => {
            let _ = writeln!(out, "{pad}// {}", strip_comment_prefix(c));
            Ok(())
        }
        SNode::Atom(a) => {
            let _ = writeln!(out, "{pad}{a};");
            Ok(())
        }
        SNode::List(items) => {
            let Some(SNode::Atom(op)) = items.first() else {
                return Err("Expected head atom in LLIR statement".into());
            };
            match op.as_str() {
                "Import" if items.len() == 2 => {
                    out.push_str(&pad);
                    out.push_str("import ");
                    emit_llh_expr(&items[1], out, 0)?;
                    out.push_str(";\n");
                    Ok(())
                }
                "Set" if items.len() == 3 => {
                    if let SNode::Atom(name) = &items[1] {
                        if is_valid_ident(name) {
                            if bound.insert(name.clone()) {
                                let _ = write!(out, "{pad}let {name} = ");
                            } else {
                                let _ = write!(out, "{pad}{name} = ");
                            }
                            emit_llh_expr(&items[2], out, 0)?;
                            out.push_str(";\n");
                            return Ok(());
                        }
                    }
                    out.push_str(&pad);
                    emit_llh_expr(node, out, 0)?;
                    out.push_str(";\n");
                    Ok(())
                }
                "Ret" if items.len() <= 2 => {
                    if items.len() == 1 {
                        let _ = writeln!(out, "{pad}return;");
                    } else {
                        let _ = write!(out, "{pad}return ");
                        emit_llh_expr(&items[1], out, 0)?;
                        out.push_str(";\n");
                    }
                    Ok(())
                }
                "P" if items.len() == 2 => {
                    let _ = write!(out, "{pad}print(");
                    emit_llh_expr(&items[1], out, 0)?;
                    out.push_str(");\n");
                    Ok(())
                }
                "Break" if items.len() == 1 => {
                    let _ = writeln!(out, "{pad}break;");
                    Ok(())
                }
                "Continue" if items.len() == 1 => {
                    let _ = writeln!(out, "{pad}continue;");
                    Ok(())
                }
                "If" if items.len() == 3 || items.len() == 4 => {
                    let _ = write!(out, "{pad}if (");
                    emit_llh_expr(&items[1], out, 0)?;
                    out.push_str(") {\n");
                    emit_llh_block(&items[2..3], out, indent + 4, bound)?;
                    if items.len() == 4 {
                        if let SNode::List(else_items) = &items[3] {
                            if matches!(else_items.first(), Some(SNode::Atom(op)) if op == "If")
                                && (else_items.len() == 3 || else_items.len() == 4)
                            {
                                let _ = write!(out, "{pad}}} else ");
                                let mut nested = String::new();
                                emit_llh_stmt(&items[3], &mut nested, indent, bound)?;
                                out.push_str(nested.trim_start_matches(' '));
                                return Ok(());
                            }
                        }
                        let _ = writeln!(out, "{pad}}} else {{");
                        emit_llh_block(&items[3..4], out, indent + 4, bound)?;
                    }
                    let _ = writeln!(out, "{pad}}}");
                    Ok(())
                }
                "Loop" if items.len() >= 2 => {
                    let _ = writeln!(out, "{pad}loop {{");
                    emit_llh_block(&items[1..], out, indent + 4, bound)?;
                    let _ = writeln!(out, "{pad}}}");
                    Ok(())
                }
                "While" if items.len() >= 3 => {
                    let _ = write!(out, "{pad}while (");
                    emit_llh_expr(&items[1], out, 0)?;
                    out.push_str(") {\n");
                    emit_llh_block(&items[2..], out, indent + 4, bound)?;
                    let _ = writeln!(out, "{pad}}}");
                    Ok(())
                }
                "For" if items.len() >= 5 => {
                    if let SNode::Atom(var) = &items[1] {
                        if is_valid_ident(var) {
                            bound.insert(var.clone());
                            let _ = write!(out, "{pad}for {var} in ");
                            emit_llh_expr(&items[2], out, 0)?;
                            out.push_str("..");
                            emit_llh_expr(&items[3], out, 0)?;
                            out.push_str(" {\n");
                            emit_llh_block(&items[4..], out, indent + 4, bound)?;
                            let _ = writeln!(out, "{pad}}}");
                            return Ok(());
                        }
                    }
                    out.push_str(&pad);
                    emit_llh_expr(node, out, 0)?;
                    out.push_str(";\n");
                    Ok(())
                }
                "Each" if items.len() >= 4 => {
                    if let SNode::Atom(var) = &items[1] {
                        if is_valid_ident(var) {
                            bound.insert(var.clone());
                            let _ = write!(out, "{pad}for {var} in ");
                            emit_llh_expr(&items[2], out, 0)?;
                            out.push_str(" {\n");
                            emit_llh_block(&items[3..], out, indent + 4, bound)?;
                            let _ = writeln!(out, "{pad}}}");
                            return Ok(());
                        }
                    }
                    out.push_str(&pad);
                    emit_llh_expr(node, out, 0)?;
                    out.push_str(";\n");
                    Ok(())
                }
                "Fn" if items.len() >= 6 => {
                    if let (
                        SNode::Atom(fname),
                        SNode::List(params),
                        SNode::Atom(arrow),
                        SNode::Atom(ret_ty),
                    ) = (&items[1], &items[2], &items[3], &items[4])
                    {
                        if is_valid_ident(fname) && arrow == "->" {
                            let mut fn_bound = HashSet::new();
                            let _ = write!(out, "{pad}fn {fname}(");
                            for (i, p) in params.iter().enumerate() {
                                let SNode::List(pair) = p else {
                                    return Err("Invalid Fn parameter in LLIR".into());
                                };
                                if pair.len() != 2 {
                                    return Err("Invalid Fn parameter pair in LLIR".into());
                                }
                                let (SNode::Atom(pn), SNode::Atom(pt)) = (&pair[0], &pair[1])
                                else {
                                    return Err("Invalid Fn parameter atom in LLIR".into());
                                };
                                fn_bound.insert(pn.clone());
                                if i > 0 {
                                    out.push_str(", ");
                                }
                                let _ = write!(out, "{pn}: {pt}");
                            }
                            let _ = writeln!(out, ") -> {ret_ty} {{");
                            emit_llh_block(&items[5..], out, indent + 4, &mut fn_bound)?;
                            let _ = writeln!(out, "{pad}}}");
                            return Ok(());
                        }
                    }
                    out.push_str(&pad);
                    emit_llh_expr(node, out, 0)?;
                    out.push_str(";\n");
                    Ok(())
                }
                _ => {
                    out.push_str(&pad);
                    emit_llh_expr(node, out, 0)?;
                    out.push_str(";\n");
                    Ok(())
                }
            }
        }
    }
}

fn is_top_level_decl(node: &SNode) -> bool {
    matches!(
        node,
        SNode::List(items) if matches!(items.first(), Some(SNode::Atom(op)) if op == "Import" || op == "Fn")
    )
}

fn is_fn_main(node: &SNode) -> bool {
    matches!(
        node,
        SNode::List(items)
            if items.len() >= 6
                && matches!((&items[0], &items[1]), (SNode::Atom(op), SNode::Atom(name)) if op == "Fn" && name == "main")
    )
}

pub fn llir_to_llh(input: &str) -> Result<String, String> {
    parse(input).map_err(|e| format!("LLIR parse error: {e}"))?;
    let nodes = parse_llir_cst(input)?;
    let has_top_stmt = nodes
        .iter()
        .any(|n| matches!(n, SNode::List(_)) && !is_top_level_decl(n));
    let has_fn_main = nodes.iter().any(is_fn_main);
    let mut out = String::new();
    let mut bound = HashSet::new();

    if has_top_stmt && !has_fn_main {
        let mut main_nodes = Vec::new();
        for node in &nodes {
            if is_top_level_decl(node) {
                emit_llh_stmt(node, &mut out, 0, &mut bound)?;
            } else {
                main_nodes.push(node.clone());
            }
        }
        out.push_str("fn main() -> Int {\n");
        let mut main_bound = HashSet::new();
        for node in &main_nodes {
            emit_llh_stmt(node, &mut out, 4, &mut main_bound)?;
        }
        out.push_str("}\n");
    } else {
        for node in &nodes {
            emit_llh_stmt(node, &mut out, 0, &mut bound)?;
        }
    }
    Ok(out)
}

// ── LLH Lexer & Parser -> LLIR ────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
enum HTokKind {
    Ident(String),
    Number(String),
    Str(String),
    Comment(String),
    At,
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Colon,
    Semi,
    DotDot,
    Arrow,
    Eq,
    EqEq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    Plus,
    PlusEq,
    Minus,
    MinusEq,
    Star,
    StarEq,
    Slash,
    SlashEq,
    Percent,
    PercentEq,
    AndAnd,
    OrOr,
    Bang,
}

#[derive(Debug, Clone)]
struct HTok {
    kind: HTokKind,
    line: usize,
    col: usize,
}

fn tokenize_llh(input: &str) -> Result<Vec<HTok>, String> {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let bytes = input.as_bytes();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut col = 1usize;
    let mut toks = Vec::new();

    while i < bytes.len() {
        let ch = input[i..].chars().next().unwrap();
        let clen = ch.len_utf8();
        match ch {
            ' ' | '\t' | '\r' => {
                i += clen;
                col += 1;
            }
            '\n' => {
                i += clen;
                line += 1;
                col = 1;
            }
            '/' if input[i..].starts_with("//") => {
                let sc = col;
                let start = i;
                while i < bytes.len() && bytes[i] != b'\n' {
                    let c = input[i..].chars().next().unwrap();
                    i += c.len_utf8();
                    col += 1;
                }
                let raw = input[start..i].trim_end_matches('\r');
                let text = raw.strip_prefix("//").unwrap_or(raw);
                let text = text.strip_prefix(' ').unwrap_or(text).to_string();
                toks.push(HTok {
                    kind: HTokKind::Comment(text),
                    line,
                    col: sc,
                });
            }
            '"' => {
                let sl = line;
                let sc = col;
                let start = i;
                i += 1;
                col += 1;
                let mut esc = false;
                let mut closed = false;
                while i < bytes.len() {
                    let c = input[i..].chars().next().unwrap();
                    i += c.len_utf8();
                    if c == '\n' {
                        line += 1;
                        col = 1;
                    } else {
                        col += 1;
                    }
                    if esc {
                        esc = false;
                        continue;
                    }
                    if c == '\\' {
                        esc = true;
                        continue;
                    }
                    if c == '"' {
                        closed = true;
                        break;
                    }
                }
                if !closed {
                    return Err(format!("{sl}:{sc}: Unterminated string literal"));
                }
                toks.push(HTok {
                    kind: HTokKind::Str(input[start..i].to_string()),
                    line: sl,
                    col: sc,
                });
            }
            '@' => {
                toks.push(HTok {
                    kind: HTokKind::At,
                    line,
                    col,
                });
                i += 1;
                col += 1;
            }
            '(' => {
                toks.push(HTok {
                    kind: HTokKind::LParen,
                    line,
                    col,
                });
                i += 1;
                col += 1;
            }
            ')' => {
                toks.push(HTok {
                    kind: HTokKind::RParen,
                    line,
                    col,
                });
                i += 1;
                col += 1;
            }
            '[' => {
                toks.push(HTok {
                    kind: HTokKind::LBracket,
                    line,
                    col,
                });
                i += 1;
                col += 1;
            }
            ']' => {
                toks.push(HTok {
                    kind: HTokKind::RBracket,
                    line,
                    col,
                });
                i += 1;
                col += 1;
            }
            '{' => {
                toks.push(HTok {
                    kind: HTokKind::LBrace,
                    line,
                    col,
                });
                i += 1;
                col += 1;
            }
            '}' => {
                toks.push(HTok {
                    kind: HTokKind::RBrace,
                    line,
                    col,
                });
                i += 1;
                col += 1;
            }
            ',' => {
                toks.push(HTok {
                    kind: HTokKind::Comma,
                    line,
                    col,
                });
                i += 1;
                col += 1;
            }
            ':' => {
                toks.push(HTok {
                    kind: HTokKind::Colon,
                    line,
                    col,
                });
                i += 1;
                col += 1;
            }
            ';' => {
                toks.push(HTok {
                    kind: HTokKind::Semi,
                    line,
                    col,
                });
                i += 1;
                col += 1;
            }
            '+' => {
                if input[i..].starts_with("+=") {
                    toks.push(HTok {
                        kind: HTokKind::PlusEq,
                        line,
                        col,
                    });
                    i += 2;
                    col += 2;
                } else {
                    toks.push(HTok {
                        kind: HTokKind::Plus,
                        line,
                        col,
                    });
                    i += 1;
                    col += 1;
                }
            }
            '*' => {
                if input[i..].starts_with("*=") {
                    toks.push(HTok {
                        kind: HTokKind::StarEq,
                        line,
                        col,
                    });
                    i += 2;
                    col += 2;
                } else {
                    toks.push(HTok {
                        kind: HTokKind::Star,
                        line,
                        col,
                    });
                    i += 1;
                    col += 1;
                }
            }
            '/' => {
                if input[i..].starts_with("/=") {
                    toks.push(HTok {
                        kind: HTokKind::SlashEq,
                        line,
                        col,
                    });
                    i += 2;
                    col += 2;
                } else {
                    toks.push(HTok {
                        kind: HTokKind::Slash,
                        line,
                        col,
                    });
                    i += 1;
                    col += 1;
                }
            }
            '%' => {
                if input[i..].starts_with("%=") {
                    toks.push(HTok {
                        kind: HTokKind::PercentEq,
                        line,
                        col,
                    });
                    i += 2;
                    col += 2;
                } else {
                    toks.push(HTok {
                        kind: HTokKind::Percent,
                        line,
                        col,
                    });
                    i += 1;
                    col += 1;
                }
            }
            '-' => {
                if input[i..].starts_with("->") {
                    toks.push(HTok {
                        kind: HTokKind::Arrow,
                        line,
                        col,
                    });
                    i += 2;
                    col += 2;
                } else if input[i..].starts_with("-=") {
                    toks.push(HTok {
                        kind: HTokKind::MinusEq,
                        line,
                        col,
                    });
                    i += 2;
                    col += 2;
                } else {
                    toks.push(HTok {
                        kind: HTokKind::Minus,
                        line,
                        col,
                    });
                    i += 1;
                    col += 1;
                }
            }
            '.' if input[i..].starts_with("..") => {
                toks.push(HTok {
                    kind: HTokKind::DotDot,
                    line,
                    col,
                });
                i += 2;
                col += 2;
            }
            '=' => {
                if input[i..].starts_with("==") {
                    toks.push(HTok {
                        kind: HTokKind::EqEq,
                        line,
                        col,
                    });
                    i += 2;
                    col += 2;
                } else {
                    toks.push(HTok {
                        kind: HTokKind::Eq,
                        line,
                        col,
                    });
                    i += 1;
                    col += 1;
                }
            }
            '!' => {
                if input[i..].starts_with("!=") {
                    toks.push(HTok {
                        kind: HTokKind::NotEq,
                        line,
                        col,
                    });
                    i += 2;
                    col += 2;
                } else {
                    toks.push(HTok {
                        kind: HTokKind::Bang,
                        line,
                        col,
                    });
                    i += 1;
                    col += 1;
                }
            }
            '<' => {
                if input[i..].starts_with("<=") {
                    toks.push(HTok {
                        kind: HTokKind::LtEq,
                        line,
                        col,
                    });
                    i += 2;
                    col += 2;
                } else {
                    toks.push(HTok {
                        kind: HTokKind::Lt,
                        line,
                        col,
                    });
                    i += 1;
                    col += 1;
                }
            }
            '>' => {
                if input[i..].starts_with(">=") {
                    toks.push(HTok {
                        kind: HTokKind::GtEq,
                        line,
                        col,
                    });
                    i += 2;
                    col += 2;
                } else {
                    toks.push(HTok {
                        kind: HTokKind::Gt,
                        line,
                        col,
                    });
                    i += 1;
                    col += 1;
                }
            }
            '&' if input[i..].starts_with("&&") => {
                toks.push(HTok {
                    kind: HTokKind::AndAnd,
                    line,
                    col,
                });
                i += 2;
                col += 2;
            }
            '|' if input[i..].starts_with("||") => {
                toks.push(HTok {
                    kind: HTokKind::OrOr,
                    line,
                    col,
                });
                i += 2;
                col += 2;
            }
            c if c.is_ascii_digit() => {
                let sc = col;
                let start = i;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                    col += 1;
                }
                if i + 1 < bytes.len() && bytes[i] == b'.' && bytes[i + 1].is_ascii_digit() {
                    i += 1;
                    col += 1;
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                        col += 1;
                    }
                }
                toks.push(HTok {
                    kind: HTokKind::Number(input[start..i].to_string()),
                    line,
                    col: sc,
                });
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let sc = col;
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                    col += 1;
                }
                toks.push(HTok {
                    kind: HTokKind::Ident(input[start..i].to_string()),
                    line,
                    col: sc,
                });
            }
            other => {
                return Err(format!(
                    "{line}:{col}: Unexpected character '{other}' in LLH source"
                ));
            }
        }
    }
    Ok(toks)
}

struct HParser {
    toks: Vec<HTok>,
    pos: usize,
}

impl HParser {
    fn peek(&self) -> Option<&HTok> {
        self.toks.get(self.pos)
    }

    fn peek_kind(&self) -> Option<&HTokKind> {
        self.toks.get(self.pos).map(|t| &t.kind)
    }

    fn bump(&mut self) -> Option<HTok> {
        if self.pos < self.toks.len() {
            let t = self.toks[self.pos].clone();
            self.pos += 1;
            Some(t)
        } else {
            None
        }
    }

    fn err_here(&self, msg: &str) -> String {
        if let Some(t) = self.peek() {
            format!("{}:{}: {msg}", t.line, t.col)
        } else {
            format!("EOF: {msg}")
        }
    }

    fn expect(&mut self, want: &HTokKind, label: &str) -> Result<(), String> {
        match self.peek_kind() {
            Some(k) if k == want => {
                self.pos += 1;
                Ok(())
            }
            _ => Err(self.err_here(&format!("Expected {label}"))),
        }
    }

    fn expect_ident(&mut self, label: &str) -> Result<String, String> {
        match self.bump() {
            Some(HTok {
                kind: HTokKind::Ident(s),
                ..
            }) => Ok(s),
            _ => Err(self.err_here(&format!("Expected {label}"))),
        }
    }

    fn parse_program(&mut self) -> Result<Vec<SNode>, String> {
        let mut out = Vec::new();
        while self.peek().is_some() {
            out.push(self.parse_stmt()?);
        }
        Ok(out)
    }

    fn parse_block(&mut self) -> Result<Vec<SNode>, String> {
        self.expect(&HTokKind::LBrace, "'{'")?;
        let mut stmts = Vec::new();
        while !matches!(self.peek_kind(), Some(HTokKind::RBrace)) {
            if self.peek().is_none() {
                return Err(self.err_here("Unclosed '{'"));
            }
            stmts.push(self.parse_stmt()?);
        }
        self.expect(&HTokKind::RBrace, "'}'")?;
        Ok(stmts)
    }

    fn wrap_block(stmts: Vec<SNode>) -> SNode {
        if stmts.len() == 1 && !matches!(stmts[0], SNode::Comment(_)) {
            stmts.into_iter().next().unwrap()
        } else {
            let mut v = vec![SNode::Atom("Do".into())];
            v.extend(stmts);
            SNode::List(v)
        }
    }

    fn parse_stmt(&mut self) -> Result<SNode, String> {
        match self.peek_kind().cloned() {
            Some(HTokKind::Comment(c)) => {
                self.pos += 1;
                Ok(SNode::Comment(format!("; {c}")))
            }
            Some(HTokKind::Ident(kw)) if kw == "import" => {
                self.pos += 1;
                let path = match self.bump() {
                    Some(HTok {
                        kind: HTokKind::Str(s),
                        ..
                    }) => s,
                    _ => return Err(self.err_here("Expected string literal after import")),
                };
                self.expect(&HTokKind::Semi, "';'")?;
                Ok(SNode::List(vec![
                    SNode::Atom("Import".into()),
                    SNode::Atom(path),
                ]))
            }
            Some(HTokKind::Ident(kw)) if kw == "let" => {
                self.pos += 1;
                let name = self.expect_ident("variable name")?;
                self.expect(&HTokKind::Eq, "'='")?;
                let expr = self.parse_expr()?;
                self.expect(&HTokKind::Semi, "';'")?;
                Ok(SNode::List(vec![
                    SNode::Atom("Set".into()),
                    SNode::Atom(name),
                    expr,
                ]))
            }
            Some(HTokKind::Ident(kw)) if kw == "return" => {
                self.pos += 1;
                if matches!(self.peek_kind(), Some(HTokKind::Semi)) {
                    self.pos += 1;
                    Ok(SNode::List(vec![SNode::Atom("Ret".into())]))
                } else {
                    let expr = self.parse_expr()?;
                    self.expect(&HTokKind::Semi, "';'")?;
                    Ok(SNode::List(vec![SNode::Atom("Ret".into()), expr]))
                }
            }
            Some(HTokKind::Ident(kw)) if kw == "print" => {
                self.pos += 1;
                self.expect(&HTokKind::LParen, "'('")?;
                let expr = self.parse_expr()?;
                self.expect(&HTokKind::RParen, "')'")?;
                self.expect(&HTokKind::Semi, "';'")?;
                Ok(SNode::List(vec![SNode::Atom("P".into()), expr]))
            }
            Some(HTokKind::Ident(kw)) if kw == "break" => {
                self.pos += 1;
                self.expect(&HTokKind::Semi, "';'")?;
                Ok(SNode::List(vec![SNode::Atom("Break".into())]))
            }
            Some(HTokKind::Ident(kw)) if kw == "continue" => {
                self.pos += 1;
                self.expect(&HTokKind::Semi, "';'")?;
                Ok(SNode::List(vec![SNode::Atom("Continue".into())]))
            }
            Some(HTokKind::Ident(kw)) if kw == "if" => {
                self.pos += 1;
                self.expect(&HTokKind::LParen, "'('")?;
                let cond = self.parse_expr()?;
                self.expect(&HTokKind::RParen, "')'")?;
                let then_blk = Self::wrap_block(self.parse_block()?);
                if matches!(self.peek_kind(), Some(HTokKind::Ident(e)) if e == "else") {
                    self.pos += 1;
                    let else_blk = if matches!(self.peek_kind(), Some(HTokKind::Ident(e)) if e == "if")
                    {
                        self.parse_stmt()?
                    } else {
                        Self::wrap_block(self.parse_block()?)
                    };
                    Ok(SNode::List(vec![
                        SNode::Atom("If".into()),
                        cond,
                        then_blk,
                        else_blk,
                    ]))
                } else {
                    Ok(SNode::List(vec![SNode::Atom("If".into()), cond, then_blk]))
                }
            }
            Some(HTokKind::Ident(kw)) if kw == "loop" => {
                self.pos += 1;
                let body = self.parse_block()?;
                let mut v = vec![SNode::Atom("Loop".into())];
                v.extend(body);
                Ok(SNode::List(v))
            }
            Some(HTokKind::Ident(kw)) if kw == "while" => {
                self.pos += 1;
                self.expect(&HTokKind::LParen, "'('")?;
                let cond = self.parse_expr()?;
                self.expect(&HTokKind::RParen, "')'")?;
                let body = self.parse_block()?;
                let mut v = vec![SNode::Atom("While".into()), cond];
                v.extend(body);
                Ok(SNode::List(v))
            }
            Some(HTokKind::Ident(kw)) if kw == "for" => {
                self.pos += 1;
                let var = self.expect_ident("loop variable")?;
                let in_kw = self.expect_ident("'in'")?;
                if in_kw != "in" {
                    return Err(self.err_here("Expected 'in' in for loop"));
                }
                let start_or_col = self.parse_expr()?;
                if matches!(self.peek_kind(), Some(HTokKind::DotDot)) {
                    self.pos += 1;
                    let end = self.parse_expr()?;
                    let body = self.parse_block()?;
                    let mut v = vec![
                        SNode::Atom("For".into()),
                        SNode::Atom(var),
                        start_or_col,
                        end,
                    ];
                    v.extend(body);
                    Ok(SNode::List(v))
                } else {
                    let body = self.parse_block()?;
                    let mut v = vec![SNode::Atom("Each".into()), SNode::Atom(var), start_or_col];
                    v.extend(body);
                    Ok(SNode::List(v))
                }
            }
            Some(HTokKind::Ident(kw)) if kw == "fn" => {
                self.pos += 1;
                let fname = self.expect_ident("function name")?;
                self.expect(&HTokKind::LParen, "'('")?;
                let mut params = Vec::new();
                while !matches!(self.peek_kind(), Some(HTokKind::RParen)) {
                    let pn = self.expect_ident("parameter name")?;
                    self.expect(&HTokKind::Colon, "':'")?;
                    let pt = self.expect_ident("parameter type")?;
                    params.push(SNode::List(vec![SNode::Atom(pn), SNode::Atom(pt)]));
                    if matches!(self.peek_kind(), Some(HTokKind::Comma)) {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                self.expect(&HTokKind::RParen, "')'")?;
                self.expect(&HTokKind::Arrow, "'->'")?;
                let ret_ty = self.expect_ident("return type")?;
                let body = self.parse_block()?;
                let mut v = vec![
                    SNode::Atom("Fn".into()),
                    SNode::Atom(fname),
                    SNode::List(params),
                    SNode::Atom("->".into()),
                    SNode::Atom(ret_ty),
                ];
                v.extend(body);
                Ok(SNode::List(v))
            }
            Some(HTokKind::Ident(name))
                if matches!(
                    self.toks.get(self.pos + 1).map(|t| &t.kind),
                    Some(
                        HTokKind::PlusEq
                            | HTokKind::MinusEq
                            | HTokKind::StarEq
                            | HTokKind::SlashEq
                            | HTokKind::PercentEq
                    )
                ) =>
            {
                self.pos += 1;
                let op = match self.bump().map(|t| t.kind) {
                    Some(HTokKind::PlusEq) => "+",
                    Some(HTokKind::MinusEq) => "-",
                    Some(HTokKind::StarEq) => "*",
                    Some(HTokKind::SlashEq) => "/",
                    Some(HTokKind::PercentEq) => "%",
                    _ => unreachable!(),
                };
                let rhs = self.parse_expr()?;
                self.expect(&HTokKind::Semi, "';'")?;
                Ok(SNode::List(vec![
                    SNode::Atom("Set".into()),
                    SNode::Atom(name.clone()),
                    SNode::List(vec![SNode::Atom(op.into()), SNode::Atom(name), rhs]),
                ]))
            }
            Some(HTokKind::Ident(name))
                if matches!(
                    self.toks.get(self.pos + 1).map(|t| &t.kind),
                    Some(HTokKind::Eq)
                ) =>
            {
                let name = name.clone();
                self.pos += 2;
                let expr = self.parse_expr()?;
                self.expect(&HTokKind::Semi, "';'")?;
                Ok(SNode::List(vec![
                    SNode::Atom("Set".into()),
                    SNode::Atom(name),
                    expr,
                ]))
            }
            _ => {
                let expr = self.parse_expr()?;
                self.expect(&HTokKind::Semi, "';'")?;
                Ok(expr)
            }
        }
    }

    fn parse_expr(&mut self) -> Result<SNode, String> {
        self.parse_or()
    }

    fn parse_or(&mut self) -> Result<SNode, String> {
        let mut lhs = self.parse_and()?;
        while matches!(self.peek_kind(), Some(HTokKind::OrOr)) {
            self.pos += 1;
            let rhs = self.parse_and()?;
            lhs = SNode::List(vec![SNode::Atom("Or".into()), lhs, rhs]);
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> Result<SNode, String> {
        let mut lhs = self.parse_eq()?;
        while matches!(self.peek_kind(), Some(HTokKind::AndAnd)) {
            self.pos += 1;
            let rhs = self.parse_eq()?;
            lhs = SNode::List(vec![SNode::Atom("And".into()), lhs, rhs]);
        }
        Ok(lhs)
    }

    fn parse_eq(&mut self) -> Result<SNode, String> {
        let mut lhs = self.parse_cmp()?;
        loop {
            let op = match self.peek_kind() {
                Some(HTokKind::EqEq) => "==",
                Some(HTokKind::NotEq) => "!=",
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_cmp()?;
            lhs = SNode::List(vec![SNode::Atom(op.into()), lhs, rhs]);
        }
        Ok(lhs)
    }

    fn parse_cmp(&mut self) -> Result<SNode, String> {
        let mut lhs = self.parse_add()?;
        loop {
            let op = match self.peek_kind() {
                Some(HTokKind::Lt) => "<",
                Some(HTokKind::LtEq) => "<=",
                Some(HTokKind::Gt) => ">",
                Some(HTokKind::GtEq) => ">=",
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_add()?;
            lhs = SNode::List(vec![SNode::Atom(op.into()), lhs, rhs]);
        }
        Ok(lhs)
    }

    fn parse_add(&mut self) -> Result<SNode, String> {
        let mut lhs = self.parse_mul()?;
        loop {
            let op = match self.peek_kind() {
                Some(HTokKind::Plus) => "+",
                Some(HTokKind::Minus) => "-",
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_mul()?;
            lhs = SNode::List(vec![SNode::Atom(op.into()), lhs, rhs]);
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<SNode, String> {
        let mut lhs = self.parse_unary()?;
        loop {
            let op = match self.peek_kind() {
                Some(HTokKind::Star) => "*",
                Some(HTokKind::Slash) => "/",
                Some(HTokKind::Percent) => "%",
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_unary()?;
            lhs = SNode::List(vec![SNode::Atom(op.into()), lhs, rhs]);
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<SNode, String> {
        match self.peek_kind() {
            Some(HTokKind::Bang) => {
                self.pos += 1;
                let inner = self.parse_unary()?;
                Ok(SNode::List(vec![SNode::Atom("Not".into()), inner]))
            }
            Some(HTokKind::Minus) => {
                self.pos += 1;
                if let Some(HTokKind::Number(n)) = self.peek_kind().cloned() {
                    self.pos += 1;
                    Ok(SNode::Atom(format!("-{n}")))
                } else {
                    let inner = self.parse_unary()?;
                    Ok(SNode::List(vec![
                        SNode::Atom("-".into()),
                        SNode::Atom("0".into()),
                        inner,
                    ]))
                }
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_args(&mut self) -> Result<Vec<SNode>, String> {
        self.expect(&HTokKind::LParen, "'('")?;
        let mut args = Vec::new();
        while !matches!(self.peek_kind(), Some(HTokKind::RParen)) {
            args.push(self.parse_expr()?);
            if matches!(self.peek_kind(), Some(HTokKind::Comma)) {
                self.pos += 1;
            } else {
                break;
            }
        }
        self.expect(&HTokKind::RParen, "')'")?;
        Ok(args)
    }

    fn parse_primary(&mut self) -> Result<SNode, String> {
        match self.bump() {
            Some(HTok {
                kind: HTokKind::Number(n),
                ..
            }) => Ok(SNode::Atom(n)),
            Some(HTok {
                kind: HTokKind::Str(s),
                ..
            }) => Ok(SNode::Atom(s)),
            Some(HTok {
                kind: HTokKind::LParen,
                ..
            }) => {
                let inner = self.parse_expr()?;
                self.expect(&HTokKind::RParen, "')'")?;
                Ok(inner)
            }
            Some(HTok {
                kind: HTokKind::LBracket,
                ..
            }) => {
                let mut v = vec![SNode::Atom("V".into())];
                while !matches!(self.peek_kind(), Some(HTokKind::RBracket)) {
                    v.push(self.parse_expr()?);
                    if matches!(self.peek_kind(), Some(HTokKind::Comma)) {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                self.expect(&HTokKind::RBracket, "']'")?;
                Ok(SNode::List(v))
            }
            Some(HTok {
                kind: HTokKind::LBrace,
                ..
            }) => {
                let mut v = vec![SNode::Atom("M".into())];
                while !matches!(self.peek_kind(), Some(HTokKind::RBrace)) {
                    let k = self.parse_expr()?;
                    self.expect(&HTokKind::Colon, "':'")?;
                    let val = self.parse_expr()?;
                    v.push(k);
                    v.push(val);
                    if matches!(self.peek_kind(), Some(HTokKind::Comma)) {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                self.expect(&HTokKind::RBrace, "'}'")?;
                Ok(SNode::List(v))
            }
            Some(HTok {
                kind: HTokKind::At, ..
            }) => {
                let op = self.expect_ident("opcode after '@'")?;
                let args = self.parse_args()?;
                let mut v = vec![SNode::Atom(op)];
                v.extend(args);
                Ok(SNode::List(v))
            }
            Some(HTok {
                kind: HTokKind::Ident(id),
                ..
            }) => {
                if matches!(self.peek_kind(), Some(HTokKind::LParen)) {
                    let args = self.parse_args()?;
                    let mut v = vec![SNode::Atom("Call".into()), SNode::Atom(id)];
                    v.extend(args);
                    Ok(SNode::List(v))
                } else {
                    Ok(SNode::Atom(id))
                }
            }
            _ => Err(self.err_here("Expected expression")),
        }
    }
}

fn emit_llir_node(node: &SNode, out: &mut String) {
    match node {
        SNode::Atom(a) => out.push_str(a),
        SNode::Comment(c) => {
            out.push_str(c);
            out.push('\n');
        }
        SNode::List(items) => {
            out.push('(');
            for (i, item) in items.iter().enumerate() {
                if i > 0 && !matches!(items[i - 1], SNode::Comment(_)) {
                    out.push(' ');
                }
                emit_llir_node(item, out);
            }
            out.push(')');
        }
    }
}

fn contains_call_main(node: &SNode) -> bool {
    match node {
        SNode::List(items) => {
            if items.len() >= 2
                && matches!((&items[0], &items[1]), (SNode::Atom(op), SNode::Atom(name)) if op == "Call" && name == "main")
            {
                return true;
            }
            items.iter().any(contains_call_main)
        }
        _ => false,
    }
}

pub fn llh_to_llir(input: &str) -> Result<String, String> {
    let toks = tokenize_llh(input)?;
    let mut parser = HParser { toks, pos: 0 };
    let parsed_nodes = parser.parse_program()?;
    let has_call_main = parsed_nodes.iter().any(contains_call_main);
    let mut nodes = Vec::with_capacity(parsed_nodes.len());
    for node in parsed_nodes {
        if !has_call_main {
            if let SNode::List(items) = &node {
                if items.len() >= 5
                    && matches!((&items[0], &items[1], &items[3]), (SNode::Atom(op), SNode::Atom(name), SNode::Atom(arrow)) if op == "Fn" && name == "main" && arrow == "->")
                    && matches!(&items[2], SNode::List(params) if params.is_empty())
                {
                    nodes.extend(items[5..].iter().cloned());
                    continue;
                }
            }
        }
        nodes.push(node);
    }
    let mut raw = String::new();
    for node in &nodes {
        emit_llir_node(node, &mut raw);
        raw.push('\n');
    }
    let formatted = format_source(&raw)?;
    parse(&formatted).map_err(|e| format!("Converted LLIR failed validation: {e}"))?;
    Ok(formatted)
}

fn unquote_str_atom(atom: &str) -> Option<String> {
    if atom.len() >= 2 && atom.starts_with('"') && atom.ends_with('"') {
        Some(atom[1..atom.len() - 1].to_string())
    } else {
        None
    }
}

fn quote_str_atom(s: &str) -> String {
    format!("\"{s}\"")
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                } else {
                    out.push(c);
                }
            }
            other => out.push(other),
        }
    }
    out
}

fn relative_from_to(from_dir: &Path, target: &Path) -> Option<PathBuf> {
    let from = normalize_path(from_dir);
    let to = normalize_path(target);
    let f_comps: Vec<_> = from.components().collect();
    let t_comps: Vec<_> = to.components().collect();
    let mut common = 0usize;
    while common < f_comps.len() && common < t_comps.len() && f_comps[common] == t_comps[common] {
        common += 1;
    }
    if common == 0 && (from.is_absolute() || to.is_absolute()) {
        return None;
    }
    let mut rel = PathBuf::new();
    for c in &f_comps[common..] {
        if matches!(c, Component::Normal(_)) {
            rel.push("..");
        }
    }
    for c in &t_comps[common..] {
        rel.push(c);
    }
    Some(rel)
}

pub fn relocate_imports(
    llir_source: &str,
    from_file: &Path,
    to_file: &Path,
) -> Result<String, String> {
    let from_dir = from_file.parent().unwrap_or_else(|| Path::new("."));
    let to_dir = to_file.parent().unwrap_or_else(|| Path::new("."));
    if normalize_path(from_dir) == normalize_path(to_dir) {
        return Ok(llir_source.to_string());
    }
    let mut nodes = parse_llir_cst(llir_source)?;
    for node in &mut nodes {
        if let SNode::List(items) = node {
            if items.len() == 2 && matches!(&items[0], SNode::Atom(op) if op == "Import") {
                if let SNode::Atom(ref mut path_atom) = items[1] {
                    if let Some(raw_path) = unquote_str_atom(path_atom) {
                        if raw_path.starts_with("std/") || raw_path.starts_with("std\\") {
                            continue;
                        }
                        let orig = from_dir.join(&raw_path);
                        if let Some(rel) = relative_from_to(to_dir, &orig) {
                            let rel_str = rel.to_string_lossy().replace('\\', "/");
                            *path_atom = quote_str_atom(&rel_str);
                        }
                    }
                }
            }
        }
    }
    let mut raw = String::new();
    for node in &nodes {
        emit_llir_node(node, &mut raw);
        raw.push('\n');
    }
    format_source(&raw)
}
