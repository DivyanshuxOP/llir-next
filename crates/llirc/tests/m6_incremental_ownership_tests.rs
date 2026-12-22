use std::time::Instant;

use llir_syntax::parser::parse_with_spans;
use llirc::ownership::{analyze_ownership_incremental, OwnershipCache};

#[test]
fn m6_incremental_cache_hits_and_invalidates_dependents_without_stale_diagnostics() {
    let mut cache = OwnershipCache::new();

    // v1: consume does NOT free h yet -> caller is clean
    let v1 = r#"(Fn consume ((h Int)) -> Int (Ret 0))
(Fn caller () -> Int (Set a (SBNew)) (Call consume a) (SBFree a) (Ret 0))
(Fn unrelated () -> Int (Set b (SBNew)) (SBFree b) (Ret 0))
(P "ok")
"#;
    let (p1, s1) = parse_with_spans(v1).unwrap();
    let r1 = analyze_ownership_incremental(&p1, Some(&s1), &mut cache);
    assert!(r1.findings.is_empty(), "v1 findings: {:?}", r1.findings);
    assert_eq!(cache.last_stats.fn_hits, 0);
    assert_eq!(cache.last_stats.fn_misses, 3);
    assert!(!cache.last_stats.top_level_hit);

    // v1 repeated unchanged -> 100% cache hit
    let r1_warm = analyze_ownership_incremental(&p1, Some(&s1), &mut cache);
    assert_eq!(r1_warm, r1);
    assert_eq!(cache.last_stats.fn_hits, 3);
    assert_eq!(cache.last_stats.fn_misses, 0);
    assert!(cache.last_stats.top_level_hit);

    // v2: edit ONLY unrelated -> consume & caller stay cached (2 hits, 1 miss)
    let v2 = r#"(Fn consume ((h Int)) -> Int (Ret 0))
(Fn caller () -> Int (Set a (SBNew)) (Call consume a) (SBFree a) (Ret 0))
(Fn unrelated () -> Int (Set b (SBNew)) (SBPush b "x") (SBFree b) (Ret 0))
(P "ok")
"#;
    let (p2, s2) = parse_with_spans(v2).unwrap();
    let r2 = analyze_ownership_incremental(&p2, Some(&s2), &mut cache);
    assert!(r2.findings.is_empty());
    assert_eq!(cache.last_stats.fn_hits, 2);
    assert_eq!(cache.last_stats.fn_misses, 1);
    assert!(cache.last_stats.top_level_hit);

    // v3: edit consume to free h -> caller MUST invalidate automatically & report E_OWN_DOUBLE_FREE
    let v3 = r#"(Fn consume ((h Int)) -> Int (SBFree h) (Ret 0))
(Fn caller () -> Int (Set a (SBNew)) (Call consume a) (SBFree a) (Ret 0))
(Fn unrelated () -> Int (Set b (SBNew)) (SBPush b "x") (SBFree b) (Ret 0))
(P "ok")
"#;
    let (p3, s3) = parse_with_spans(v3).unwrap();
    let r3 = analyze_ownership_incremental(&p3, Some(&s3), &mut cache);
    assert_eq!(
        cache.last_stats.fn_hits, 1,
        "only unrelated should hit cache: {:?}",
        cache.last_stats
    );
    assert_eq!(cache.last_stats.fn_misses, 2);
    assert!(
        r3.findings
            .iter()
            .any(|f| f.scope == "caller" && f.code == "E_OWN_DOUBLE_FREE"),
        "expected caller E_OWN_DOUBLE_FREE, got {:?}",
        r3.findings
    );

    // v4: delete caller -> stale finding MUST disappear immediately
    let v4 = r#"(Fn consume ((h Int)) -> Int (SBFree h) (Ret 0))
(Fn unrelated () -> Int (Set b (SBNew)) (SBPush b "x") (SBFree b) (Ret 0))
(P "ok")
"#;
    let (p4, s4) = parse_with_spans(v4).unwrap();
    let r4 = analyze_ownership_incremental(&p4, Some(&s4), &mut cache);
    assert!(
        r4.findings.is_empty(),
        "deleted caller left stale findings: {:?}",
        r4.findings
    );
}

#[test]
fn m6_large_multifunction_incremental_edit_reuses_unchanged_functions() {
    let mut src_a = String::new();
    let mut src_b = String::new();
    for i in 0..40 {
        src_a.push_str(&format!(
            "(Fn f{i} () -> Int (Set h (SBNew)) (If (== 1 1) (SBFree h) (SBFree h)) (Ret 0))\n"
        ));
        if i == 20 {
            src_b.push_str(&format!(
                "(Fn f{i} () -> Int (Set h (SBNew)) (SBPush h \"edited\") (If (== 1 1) (SBFree h) (SBFree h)) (Ret 0))\n"
            ));
        } else {
            src_b.push_str(&format!(
                "(Fn f{i} () -> Int (Set h (SBNew)) (If (== 1 1) (SBFree h) (SBFree h)) (Ret 0))\n"
            ));
        }
    }
    src_a.push_str("(P \"done\")\n");
    src_b.push_str("(P \"done\")\n");

    let (pa, sa) = parse_with_spans(&src_a).unwrap();
    let (pb, sb) = parse_with_spans(&src_b).unwrap();
    let mut cache = OwnershipCache::new();

    let t0 = Instant::now();
    let ra = analyze_ownership_incremental(&pa, Some(&sa), &mut cache);
    let cold_us = t0.elapsed().as_micros();
    assert!(ra.findings.is_empty());
    assert_eq!(cache.last_stats.fn_hits, 0);
    assert_eq!(cache.last_stats.fn_misses, 40);

    let t1 = Instant::now();
    let rb = analyze_ownership_incremental(&pb, Some(&sb), &mut cache);
    let warm_us = t1.elapsed().as_micros();
    assert!(rb.findings.is_empty());
    assert_eq!(cache.last_stats.fn_hits, 39);
    assert_eq!(cache.last_stats.fn_misses, 1);
    assert!(cache.last_stats.top_level_hit);

    println!("M6_LARGE_40FN: cold_us={cold_us} warm_1edit_us={warm_us} hits=39/40");
}
