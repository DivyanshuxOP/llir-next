use llir_syntax::convert::{llh_to_llir, llir_to_llh, relocate_imports};
use llir_syntax::parser::parse;
use std::path::Path;

fn assert_llir_roundtrip(src: &str) {
    let ast_before = parse(src).expect("initial LLIR should parse");
    let llh = llir_to_llh(src).expect("llir_to_llh should succeed");
    let back = llh_to_llir(&llh).expect("llh_to_llir should succeed");
    let ast_after = parse(&back).expect("roundtripped LLIR should parse");
    assert_eq!(
        ast_before, ast_after,
        "AST mismatch after roundtrip.\nLLH:\n{llh}\nLLIR:\n{back}"
    );
}

#[test]
fn roundtrip_functions_let_reassign_and_control_flow() {
    let src = r#"
;; helper function
(Fn sum_to ((n Int)) -> Int
    (Set acc 0)
    (For i 1 (+ n 1)
        (If (== (% i 2) 0)
            (Set acc (+ acc i))
            (Do (Set acc (+ acc 1)) (Set acc (+ acc 0)))
        )
    )
    (Ret acc)
)
(Fn main () -> Int
    (Set x 5)
    (Set x (+ x 1))
    (While (> x 0)
        (If (== x 3) (Break))
        (Set x (- x 1))
    )
    (P (Call sum_to 4))
    (Ret 0)
)
(P (Call main))
"#;
    let llh = llir_to_llh(src).expect("llir_to_llh");
    assert!(llh.contains("// helper function"));
    assert!(llh.contains("let acc = 0;"));
    assert!(llh.contains("acc = acc + i;"));
    assert!(llh.contains("let x = 5;"));
    assert!(llh.contains("x = x + 1;"));
    assert_llir_roundtrip(src);
}

#[test]
fn roundtrip_top_level_script_wraps_and_unwraps_main() {
    let src = r#"
(Import "std/math.llir")
(Fn inc ((x Int)) -> Int (Ret (+ x 1)))
(Set a 10)
(Set a (+ a 2))
(P (Call inc a))
"#;
    let llh = llir_to_llh(src).expect("llir_to_llh");
    assert!(llh.contains("import \"std/math.llir\";"));
    assert!(llh.contains("fn main() -> Int {"));
    assert!(llh.contains("    let a = 10;"));
    assert!(llh.contains("    a = a + 2;"));
    assert_llir_roundtrip(src);

    let back = llh_to_llir(&llh).expect("llh_to_llir");
    assert!(
        !back.contains("(Fn main"),
        "fn main without Call main should unwrap back to top-level:\n{back}"
    );
}

#[test]
fn roundtrip_containers_precedence_escapes_and_at_op() {
    let src = r#"
(Set nums (V 1 2 3))
(Set cfg (M "host" "127.0.0.1" "msg" "hi\n\"there\""))
(Set check (And (Or (> 3 1) (== 1 2)) (Not (< 5 2))))
(Set math (* (+ 1 2) (- 9 (/ 8 2))))
(Set first (VGet nums 0))
(Each item nums
    (P item)
)
(P check)
(P math)
(P first)
(P cfg)
"#;
    let llh = llir_to_llh(src).expect("llir_to_llh");
    assert!(llh.contains("[1, 2, 3]"));
    assert!(llh.contains(r#"{"host": "127.0.0.1", "msg": "hi\n\"there\""}"#));
    assert!(llh.contains("@VGet(nums, 0)"));
    assert!(llh.contains("(1 + 2) * (9 - 8 / 2)"));
    assert_llir_roundtrip(src);
}

#[test]
fn llh_to_llir_to_llh_preserves_semantics() {
    let llh_src = r#"
fn fib(n: Int) -> Int {
    if (n <= 1) {
        return n;
    }
    return fib(n - 1) + fib(n - 2);
}

fn main() -> Int {
    let items = [10, 20, 30];
    let total = 0;
    for x in items {
        total = total + x;
    }
    print(total + fib(6));
}
"#;
    let llir = llh_to_llir(llh_src).expect("llh_to_llir");
    let llh2 = llir_to_llh(&llir).expect("llir_to_llh");
    let llir2 = llh_to_llir(&llh2).expect("second llh_to_llir");
    assert_eq!(parse(&llir).unwrap(), parse(&llir2).unwrap());
}

#[test]
fn relocate_imports_updates_relative_and_keeps_std() {
    let src = "(Import \"std/io.llir\")\n(Import \"helper.llir\")\n(P 1)\n";
    let relocated = relocate_imports(
        src,
        Path::new("src/app.llir"),
        Path::new("human/sub/app.llh"),
    )
    .expect("relocate_imports");
    assert!(relocated.contains("(Import \"std/io.llir\")"));
    assert!(relocated.contains("(Import \"../../src/helper.llir\")"));
}

#[test]
fn roundtrip_else_if_loop_and_compound_assignments() {
    let llh_src = r#"
fn classify(n: Int) -> Int {
    if (n < 0) {
        return -1;
    } else if (n == 0) {
        return 0;
    } else {
        return 1;
    }
}

fn main() -> Int {
    let x = 10;
    x += 5;
    x -= 3;
    x *= 2;
    x /= 4;
    x %= 5;
    loop {
        if (x <= 1) {
            break;
        }
        x -= 1;
    }
    print(classify(x));
}
"#;
    let llir = llh_to_llir(llh_src).expect("llh_to_llir");
    assert!(llir.contains("(Loop"));
    let llh2 = llir_to_llh(&llir).expect("llir_to_llh");
    assert!(llh2.contains("} else if (n == 0) {"));
    assert!(llh2.contains("loop {"));
    let llir2 = llh_to_llir(&llh2).expect("second llh_to_llir");
    assert_eq!(parse(&llir).unwrap(), parse(&llir2).unwrap());
}

#[test]
fn leading_utf8_bom_accepted_across_llir_llh_and_format() {
    let llir_bom = "\u{feff}(Import \"std/strings.llir\")\n(P \"ok\")\n(Ret 0)\n";
    let llh = llir_to_llh(llir_bom).expect("llir_to_llh with BOM");
    assert!(!llh.contains('\u{feff}'), "converted llh must not keep BOM");
    let llir_back = llh_to_llir(&format!("\u{feff}{llh}")).expect("llh_to_llir with BOM");
    assert_eq!(parse(llir_bom).unwrap(), parse(&llir_back).unwrap());
    let formatted = llir_syntax::formatter::format_source(llir_bom).expect("format with BOM");
    assert_eq!(parse(llir_bom).unwrap(), parse(&formatted).unwrap());
}

#[test]
fn roundtrip_enum_variant_and_match() {
    let llir_src =
        "(Enum Shape (Circle Int) (Empty))\n(Set s (Variant Shape Circle 7))\n(Match Shape s (Circle r (P r)) (Empty (P 0)))\n(Ret 0)\n";
    let llh = llir_to_llh(llir_src).expect("llir_to_llh");
    let llir_back = llh_to_llir(&llh).expect("llh_to_llir");
    assert_eq!(parse(llir_src).unwrap(), parse(&llir_back).unwrap());
}
