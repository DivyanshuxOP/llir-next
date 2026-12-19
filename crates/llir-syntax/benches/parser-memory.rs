use llir_syntax::parser::parse_with_imports;
use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

const FORM_COUNT: usize = 25_000;
const WARMUP_RUNS: usize = 2;
const MEASURED_RUNS: usize = 7;

static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);
static PEAK_LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);
static ALLOCATION_CALLS: AtomicUsize = AtomicUsize::new(0);
static REQUESTED_BYTES: AtomicUsize = AtomicUsize::new(0);

struct CountingAllocator;

#[global_allocator]
static GLOBAL_ALLOCATOR: CountingAllocator = CountingAllocator;

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            record_allocation(layout.size());
        }
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if !pointer.is_null() {
            record_allocation(layout.size());
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) };
        subtract_live_bytes(layout.size());
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let new_pointer = unsafe { System.realloc(pointer, layout, new_size) };
        if !new_pointer.is_null() {
            ALLOCATION_CALLS.fetch_add(1, Ordering::Relaxed);
            REQUESTED_BYTES.fetch_add(new_size, Ordering::Relaxed);
            if new_size >= layout.size() {
                add_live_bytes(new_size - layout.size());
            } else {
                subtract_live_bytes(layout.size() - new_size);
            }
        }
        new_pointer
    }
}

#[derive(Clone, Copy)]
struct Sample {
    calls: usize,
    requested_bytes: usize,
    peak_live_bytes: usize,
}

fn record_allocation(size: usize) {
    ALLOCATION_CALLS.fetch_add(1, Ordering::Relaxed);
    REQUESTED_BYTES.fetch_add(size, Ordering::Relaxed);
    add_live_bytes(size);
}

fn add_live_bytes(size: usize) {
    let live = LIVE_BYTES.fetch_add(size, Ordering::Relaxed) + size;
    let mut peak = PEAK_LIVE_BYTES.load(Ordering::Relaxed);
    while live > peak {
        match PEAK_LIVE_BYTES.compare_exchange_weak(
            peak,
            live,
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            Ok(_) => break,
            Err(observed) => peak = observed,
        }
    }
}

fn subtract_live_bytes(size: usize) {
    LIVE_BYTES.fetch_sub(size, Ordering::Relaxed);
}

fn reset_counters() -> usize {
    let baseline = LIVE_BYTES.load(Ordering::Relaxed);
    PEAK_LIVE_BYTES.store(baseline, Ordering::Relaxed);
    ALLOCATION_CALLS.store(0, Ordering::Relaxed);
    REQUESTED_BYTES.store(0, Ordering::Relaxed);
    baseline
}

fn take_sample(baseline_live_bytes: usize) -> Sample {
    Sample {
        calls: ALLOCATION_CALLS.load(Ordering::Relaxed),
        requested_bytes: REQUESTED_BYTES.load(Ordering::Relaxed),
        peak_live_bytes: PEAK_LIVE_BYTES
            .load(Ordering::Relaxed)
            .saturating_sub(baseline_live_bytes),
    }
}

fn median(mut values: Vec<usize>) -> usize {
    values.sort_unstable();
    values[values.len() / 2]
}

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

        let mut samples = Vec::with_capacity(MEASURED_RUNS);
        for _ in 0..MEASURED_RUNS {
            let baseline = reset_counters();
            let parsed = parse_with_imports(black_box(&source), Some(&root))
                .expect("parse benchmark source with imports");
            black_box(&parsed);
            drop(parsed);
            samples.push(take_sample(baseline));
        }

        println!(
        "fixture={} bytes={} median_allocation_calls={} median_requested_bytes={} median_peak_live_bytes={}",
        name,
        source.len(),
        median(samples.iter().map(|sample| sample.calls).collect()),
        median(
            samples
                .iter()
                .map(|sample| sample.requested_bytes)
                .collect()
        ),
        median(
            samples
                .iter()
                .map(|sample| sample.peak_live_bytes)
                .collect()
        ),
    );
    }
}
