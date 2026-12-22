use std::time::Instant;

use llir_syntax::parser::parse_with_spans;
use llirc::ownership::{analyze_ownership_incremental, analyze_strbuf_ownership, OwnershipCache};

#[test]
fn m8_sparse_checkpoints_bound_memory_from_100_to_5000_statements() {
    for n in [100usize, 500, 1000, 5000] {
        // Each iteration emits 2 statements (SBNew + SBFree) -> total 2*n statements?
        // Keep exact total statement count == n (pairs of SBNew/SBFree).
        let pairs = n / 2;
        let mut base = String::new();
        for i in 0..pairs {
            base.push_str(&format!("(Set h{i} (SBNew))\n(SBFree h{i})\n"));
        }
        let v1 = format!("{base}(P \"v1\")\n");
        let v2 = format!("{base}(P \"v2\")\n");

        let (p1, s1) = parse_with_spans(&v1).unwrap();
        let (p2, s2) = parse_with_spans(&v2).unwrap();
        let mut cache = OwnershipCache::new();

        let t0 = Instant::now();
        let r1 = analyze_ownership_incremental(&p1, Some(&s1), &mut cache);
        let cold_us = t0.elapsed().as_micros();

        let full1 = analyze_strbuf_ownership(&p1, Some(&s1));
        assert_eq!(r1, full1, "cold mismatch at n={n}");

        let t1 = Instant::now();
        let r2 = analyze_ownership_incremental(&p2, Some(&s2), &mut cache);
        let warm_us = t1.elapsed().as_micros();

        let full2 = analyze_strbuf_ownership(&p2, Some(&s2));
        assert_eq!(r2, full2, "warm mismatch at n={n}");

        let cps = cache.retained_checkpoints();
        let meta = cache.retained_meta_len();
        assert!(cps <= 128, "checkpoints exceeded cap at n={n}: {cps}");
        assert_eq!(meta, n + 1);
        println!(
            "M8_SCALE n={n} meta={meta} checkpoints={cps} cold_us={cold_us} warm_us={warm_us}"
        );
    }
}

#[test]
fn m8_randomized_edits_match_full_analysis_exactly() {
    let mut state: u64 = 0x5EED_C0DE_2026_1222;
    let mut next_rand = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };

    let mut stmts: Vec<String> = (0..40)
        .map(|i| {
            if i % 2 == 0 {
                format!("(Set h{} (SBNew))", i / 2)
            } else {
                format!("(SBFree h{})", i / 2)
            }
        })
        .collect();

    let mut cache = OwnershipCache::new();
    for step in 0..40 {
        let r = next_rand() % 4;
        let idx = (next_rand() as usize) % stmts.len().max(1);
        match r {
            0 => stmts.push(format!("(Set tmp{step} 1)")),
            1 => {
                // Inject a double-free or safe print at random spot
                let h = (next_rand() as usize) % 20;
                stmts.insert(idx, format!("(SBFree h{h})"));
            }
            2 if stmts.len() > 10 => {
                stmts.remove(idx);
            }
            _ => {
                let h = (next_rand() as usize) % 20;
                stmts[idx] = format!("(SBPush h{h} \"e{step}\")");
            }
        }
        let src = stmts.join("\n") + "\n";
        let (prog, spans) = parse_with_spans(&src).unwrap();
        let inc = analyze_ownership_incremental(&prog, Some(&spans), &mut cache);
        let full = analyze_strbuf_ownership(&prog, Some(&spans));
        assert_eq!(inc, full, "mismatch on random edit step={step}");
    }
}
