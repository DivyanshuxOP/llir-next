pub mod codegen;
mod json_escape;
pub mod lsp;
pub mod manifest;
pub mod ownership;
pub use json_escape::json_escape;

/// Classify a compiler/parser error message into one stable diagnostic code
/// shared by CLI JSON diagnostics, `llirc explain`, and the LSP server.
pub fn classify_diagnostic_code(phase: &str, message: &str) -> &'static str {
    let lower = message.to_ascii_lowercase();
    if lower.contains("disabled by --cap") || lower.contains("capability") {
        "E_CAPABILITY"
    } else if lower.contains("error accessing input file")
        || lower.contains("exceeds 16 mib limit")
        || lower.contains("error writing")
    {
        "E_IO"
    } else if phase == "parse" {
        "E_SYNTAX"
    } else if lower.contains("unused result") {
        "E_RESULT"
    } else if lower.contains("type")
        || lower.contains("cannot change type")
        || lower.contains("mismatch")
        || lower.contains("require numeric")
        || lower.contains("expected ")
    {
        "E_TYPE"
    } else if lower.contains("undefined")
        || lower.contains("unknown")
        || lower.contains("not found")
    {
        "E_UNBOUND"
    } else if lower.contains("expects") || lower.contains("arity") || lower.contains("argument") {
        "E_ARITY"
    } else if lower.contains("gcc")
        || lower.contains("clang")
        || lower.contains("linker")
        || lower.contains("native")
    {
        "E_NATIVE"
    } else {
        "E_CODEGEN"
    }
}

/// Safe manual repair guidance for a stable diagnostic code.
/// Never auto-grants capabilities or weakens security checks.
pub fn diagnostic_next_action(code: &str) -> Option<&'static str> {
    match code {
        "E_SYNTAX" => Some("Parsing failed. Check parentheses, string escapes and imported files at the reported location."),
        "E_RESULT" => Some("Handle Result explicitly with Set, Ret, Try, IsOk, ResultValue, ResultError, or UnwrapOr."),
        "E_TYPE" => Some("Types are incompatible. Check the original binding and argument types. Use (Str value) to convert a number to text."),
        "E_ARITY" => Some("Check function/opcode arity (wrong number of arguments). Compare the call with its signature, for example (Len text)."),
        "E_UNBOUND" => Some("A name could not be resolved. Check spelling, scope and imports, and bind variables with Set before reading them."),
        "E_CAPABILITY" => Some("An operation requires a disabled capability. Review security scope and manifest before passing explicit --cap=<name> (never auto-granted)."),
        "E_IO" => Some("File access failed. Check the path, permissions, output directory and 16 MiB source limit."),
        "E_NATIVE" => Some("Native compilation or linking failed. Check the C compiler and required libraries. Run llirc check to isolate source errors."),
        "E_CODEGEN" => Some("The compiler could not lower the program. Inspect the reported expression with llirc inspect --ast and reduce it to a minimal example."),
        "E_CLI" => Some("The command or its options are incompatible. Run llirc --help to check supported combinations."),
        "E_OWN_DOUBLE_FREE" => Some("Release each acquired StrBuf handle at most once per ownership path."),
        "E_OWN_USE_AFTER_FREE" => Some("Avoid using a StrBuf handle after SBFree; copy its text with SBStr before freeing."),
        "E_OWN_LEAK" => Some("Call (SBFree handle) before leaving scope or return the handle to transfer ownership."),
        _ => None,
    }
}
