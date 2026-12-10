//! C identifier and literal formatting helpers used by code generation.
use super::CodegenError;

fn is_c_reserved(name: &str) -> bool {
    matches!(
        name,
        "auto"
            | "break"
            | "case"
            | "char"
            | "const"
            | "continue"
            | "default"
            | "do"
            | "double"
            | "else"
            | "enum"
            | "extern"
            | "float"
            | "for"
            | "goto"
            | "if"
            | "inline"
            | "int"
            | "long"
            | "register"
            | "restrict"
            | "return"
            | "short"
            | "signed"
            | "sizeof"
            | "static"
            | "struct"
            | "switch"
            | "typedef"
            | "union"
            | "unsigned"
            | "void"
            | "volatile"
            | "while"
            | "_Alignas"
            | "_Alignof"
            | "_Atomic"
            | "_Bool"
            | "_Complex"
            | "_Generic"
            | "_Imaginary"
            | "_Noreturn"
            | "_Static_assert"
            | "_Thread_local"
            | "main"
            | "system"
            | "abort"
            | "exit"
            | "printf"
            | "snprintf"
            | "fopen"
            | "fclose"
            | "fread"
            | "fwrite"
            | "fputs"
            | "socket"
            | "bind"
            | "listen"
            | "accept"
            | "send"
            | "recv"
            | "close"
            | "closesocket"
            | "shutdown"
            | "NULL"
            | "EOF"
            | "stdin"
            | "stdout"
            | "stderr"
    )
}

pub(super) fn validate_ident(name: &str) -> Result<(), CodegenError> {
    if name.is_empty() || name.len() > 64 {
        return Err(CodegenError::CompileError(format!(
            "Invalid identifier length: '{}'",
            name
        )));
    }
    if name.starts_with('_') || name.starts_with("llir_") {
        return Err(CodegenError::CompileError(format!(
            "Reserved identifier prefix: '{}'",
            name
        )));
    }
    if is_c_reserved(name) {
        return Err(CodegenError::CompileError(format!(
            "Reserved keyword cannot be used as identifier: '{}'",
            name
        )));
    }
    let mut chars = name.chars();
    let first = chars.next().unwrap();
    if !(first.is_ascii_alphabetic() || first == '_') {
        return Err(CodegenError::CompileError(format!(
            "Invalid identifier start character: '{}'",
            name
        )));
    }
    for c in chars {
        if !(c.is_ascii_alphanumeric() || c == '_') {
            return Err(CodegenError::CompileError(format!(
                "Invalid character '{}' in identifier '{}'",
                c, name
            )));
        }
    }
    Ok(())
}

pub(super) fn c_var_name(name: &str) -> String {
    format!("llir_v_{}", name)
}

pub(super) fn c_own_name(name: &str) -> String {
    format!("llir_own_{}", name)
}

pub(super) fn c_fn_name(name: &str) -> String {
    format!("llir_fn_{}", name)
}

pub(super) fn escape_c_string(s: &str) -> Result<String, CodegenError> {
    if s.contains('\0') {
        return Err(CodegenError::CompileError(
            "Embedded NUL byte in string literal is not allowed".to_string(),
        ));
    }
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '?' => out.push_str("\\?"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                let mut utf8 = [0u8; 4];
                for byte in c.encode_utf8(&mut utf8).as_bytes() {
                    out.push_str(&format!("\\{:03o}", byte));
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
    Ok(out)
}

pub(super) fn validate_kv_literal(key: &str) -> Result<(), CodegenError> {
    if key.is_empty() || key.len() > 128 {
        return Err(CodegenError::CompileError(format!(
            "KV key length must be 1..=128 bytes: '{}'",
            key
        )));
    }
    if !key
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(CodegenError::CompileError(format!(
            "KV key contains disallowed characters (only [A-Za-z0-9_-] allowed): '{}'",
            key
        )));
    }
    Ok(())
}

pub(super) fn format_c_i32(n: i32) -> String {
    if n == i32::MIN {
        "(-2147483647 - 1)".to_string()
    } else {
        n.to_string()
    }
}

pub(super) fn format_c_f64(f: f64) -> Result<String, CodegenError> {
    if !f.is_finite() {
        return Err(CodegenError::CompileError(
            "Non-finite floating-point literal is not allowed".to_string(),
        ));
    }
    let s = format!("{:?}", f);
    if s.contains('.') || s.contains('e') || s.contains('E') {
        Ok(s)
    } else {
        Ok(format!("{}.0", s))
    }
}

#[cfg(test)]
mod c_string_escape_tests {
    use super::escape_c_string;

    #[test]
    fn control_escapes_do_not_consume_following_hex_digits() {
        assert_eq!(escape_c_string("\u{1}A").unwrap(), "\"\\001A\"");
    }

    #[test]
    fn unicode_control_escapes_preserve_utf8_bytes() {
        assert_eq!(escape_c_string("\u{85}").unwrap(), "\"\\302\\205\"");
    }
}
