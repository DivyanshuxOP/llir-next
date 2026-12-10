use llir_syntax::parser::parse;
use std::hint::black_box;
use std::time::Instant;

const FORM_COUNT: usize = 25_000;
const WARMUP_RUNS: usize = 2;
const MEASURED_RUNS: usize = 7;

fn main() {
    let row = r#"(Set sample "a moderately long literal value for parser allocation measurement")"#;
    let source = format!("{row}\n").repeat(FORM_COUNT);

    for _ in 0..WARMUP_RUNS {
        black_box(parse(black_box(&source)).expect("parse benchmark source"));
    }

    let mut samples_ms = Vec::with_capacity(MEASURED_RUNS);
    for _ in 0..MEASURED_RUNS {
        let start = Instant::now();
        black_box(parse(black_box(&source)).expect("parse benchmark source"));
        samples_ms.push(start.elapsed().as_secs_f64() * 1_000.0);
    }
    samples_ms.sort_by(f64::total_cmp);

    println!(
        "bytes={} forms={} tokens={} median_ms={:.3} samples_ms={:?}",
        source.len(),
        FORM_COUNT,
        FORM_COUNT * 5,
        samples_ms[MEASURED_RUNS / 2],
        samples_ms,
    );
}
