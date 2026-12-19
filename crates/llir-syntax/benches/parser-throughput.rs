use llir_syntax::parser::parse_with_imports;
use std::hint::black_box;
use std::path::Path;
use std::time::Instant;

const FORM_COUNT: usize = 25_000;
const WARMUP_RUNS: usize = 2;
const MEASURED_RUNS: usize = 7;

fn corpora() -> Vec<(&'static str, String)> {
    let row = r#"(Set sample "a moderately long literal value for parser allocation measurement")"#;
    vec![
        ("repeated_literals", format!("{row}\n").repeat(FORM_COUNT)),
        (
            "web_starter",
            include_str!("../../../examples/web_starter/main.llir").to_owned(),
        ),
        (
            "discord_bot",
            include_str!("../../../examples/discord_bot.llir").to_owned(),
        ),
        (
            "discord_stdlib",
            include_str!("../../../std/discord.llir").to_owned(),
        ),
    ]
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (name, source) in corpora() {
        for _ in 0..WARMUP_RUNS {
            black_box(
                parse_with_imports(black_box(&source), Some(&root))
                    .expect("parse benchmark source with imports"),
            );
        }

        let mut samples_ms = Vec::with_capacity(MEASURED_RUNS);
        for _ in 0..MEASURED_RUNS {
            let start = Instant::now();
            black_box(
                parse_with_imports(black_box(&source), Some(&root))
                    .expect("parse benchmark source with imports"),
            );
            samples_ms.push(start.elapsed().as_secs_f64() * 1_000.0);
        }
        samples_ms.sort_by(f64::total_cmp);

        println!(
            "fixture={} bytes={} median_ms={:.3} samples_ms={:?}",
            name,
            source.len(),
            samples_ms[MEASURED_RUNS / 2],
            samples_ms,
        );
    }
}
