# Compiler Timing Output

`llirc --timings=json` reports compiler cost without mixing it with the generated program's runtime cost. The flag is opt-in and writes one JSON object to stderr so build logs and program output remain usable.

```powershell
llirc check examples/hello.llir --timings=json
llirc examples/hello.llir -o hello.exe --timings=json
```

Example shape:

```json
{
  "schema_version": 1,
  "status": "ok",
  "mode": "compile",
  "phases_ns": {
    "import": 12000,
    "lex": 23000,
    "parse": 17000,
    "codegen": 88000,
    "analysis": 31000,
    "codegen_setup": 2000,
    "type_inference": 12000,
    "symbol_analysis": 17000,
    "lower_emit": 56000,
    "runtime_cache": 9000,
    "native_compile_link": 920000
  },
  "counts": {
    "source_bytes": 150,
    "tokens": 24,
    "generated_c_bytes": 14000
  },
  "peak_rss_bytes": 12582912,
  "total_ns": 1190000
}
```

Durations are nanoseconds. `source_bytes` and `tokens` include each distinct imported source once. The import phase is file reading, import resolution, and other parser front-end work excluding the measured lex and parse intervals. `codegen` is the end-to-end code-generation interval. `analysis` aggregates codegen setup, function collection/type inference, and symbol/worker/global analysis. `codegen_setup` covers capability checks and C preamble preparation through UI presence discovery. `type_inference` includes function collection and iterative signature inference. `symbol_analysis` covers local/scope discovery, worker/serve/UI collection, promotion, and associated safety checks. `lower_emit` covers C declarations and statement/function/route lowering and final emission. These are implementation boundaries in the current codegen function, not separate compiler IR passes. `native_compile_link` is one compiler/linker subprocess interval. `runtime_cache` is cache lookup and any build preparation. `peak_rss_bytes` is the compiler process high-water working set on Windows and `VmHWM` on Linux; unsupported operating systems or OS-query failures return `null`.

In `check` mode, runtime cache and native compile/link phases are zero because those phases do not run. In C-emission mode, only source parsing and code generation run. For `run`, the record describes compilation before the generated program starts; it does not include application runtime.

These values are for profiling a single invocation, not a benchmark result. Compare optimized and baseline builds using repeated, equivalent workloads and report median/tail latency, CPU, compiler RSS, generated binary RSS, startup, and artifact size separately. Failed-build timing records, cache hit/miss reporting, and watch rebuild metrics remain follow-up work in the [compiler timing plan](../superpowers/plans/2026-12-08-compiler-phase-timings.md).

## Repeated compiler workloads

The deterministic CLI corpus generator in [`scripts/benchmark_compiler.py`](../../scripts/benchmark_compiler.py) measures four source shapes: a tiny input, 256 statements, 2,048 statements, and a root importing eight modules with 128 statements each. It defaults to one discarded warmup and five measured `check` runs, and records per-phase raw samples plus median and nearest-rank p95.

Build the compiler in release mode and run the same corpus on each platform:

```powershell
cargo build --release --locked -p llirc
python scripts/benchmark_compiler.py --llirc target/release/llirc.exe --runs 5 --warmups 1 --output docs/performance/compiler-baseline-windows.json
```

```bash
cargo build --release --locked -p llirc
python3 scripts/benchmark_compiler.py --llirc target/release/llirc --runs 5 --warmups 1 --output docs/performance/compiler-baseline-linux.json
```

Retain both JSON reports with the compiler revision, OS, processor, logical CPU count, and toolchain details. The current corpus exercises parse/import/codegen in `check` mode; a separate matched native compile/link corpus is still required before drawing conclusions about the full compiler pipeline.
