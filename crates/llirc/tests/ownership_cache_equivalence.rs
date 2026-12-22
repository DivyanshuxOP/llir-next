use llir_syntax::parser::parse_with_spans;
use llirc::ownership::{analyze_ownership_incremental, analyze_strbuf_ownership, OwnershipCache};

#[test]
fn incremental_reports_match_fresh_analysis_across_edit_sequence() {
    let revisions = [
        "(Fn consume ((h Int)) -> Int (Ret 0))\n(Fn caller () -> Int (Set a (SBNew)) (Call consume a) (SBFree a) (Ret 0))\n(P \"ok\")\n",
        "(Fn consume ((h Int)) -> Int (SBFree h) (Ret 0))\n(Fn caller () -> Int (Set a (SBNew)) (Call consume a) (SBFree a) (Ret 0))\n(P \"ok\")\n",
        "(Fn consume ((h Int)) -> Int (SBFree h) (Ret 0))\n(Fn caller () -> Int (Set a (SBNew)) (Call consume a) (Ret 0))\n(P \"ok\")\n",
        "(Fn consume ((h Int)) -> Int (Ret 0))\n(Fn caller () -> Int (Set a (SBNew)) (Call consume a) (SBFree a) (Ret 0))\n(P \"ok\")\n",
    ];
    let mut cache = OwnershipCache::new();
    for (revision, source) in revisions.iter().enumerate() {
        let (program, spans) = parse_with_spans(source).unwrap();
        let incremental = analyze_ownership_incremental(&program, Some(&spans), &mut cache);
        let fresh = analyze_strbuf_ownership(&program, Some(&spans));
        if revision == 1 {
            assert_eq!(fresh.findings.len(), 1);
            assert_eq!(fresh.findings[0].code, "E_OWN_DOUBLE_FREE");
            assert_eq!(fresh.findings[0].scope, "caller");
        } else {
            assert!(fresh.findings.is_empty(), "revision {revision}: {fresh:?}");
        }
        assert_eq!(incremental, fresh, "revision {revision}");
        let repeated = analyze_ownership_incremental(&program, Some(&spans), &mut cache);
        assert_eq!(repeated, fresh, "repeated revision {revision}");
    }
}
