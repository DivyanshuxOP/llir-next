# Compiler import setup optimization — 2026-12-12

## Change

The parser previously canonicalized the source directory and source file before parsing every input, including files with no imports. `ImportParseState` now resolves the canonical import root and registers the root source file only when it encounters the first valid top-level `(Import ...)` form. Imports still resolve and enforce project-root containment through canonical paths.

## Windows phase-timing comparison

Five measured `check` runs plus one warmup, using the same release compiler before and after the change and the synthetic-plus-examples corpus. Values are median `import` phase time from `--timings=json`.

| Workload | Before | After | Change |
|---|---:|---:|---:|
| Small source | 0.61 ms | 0.09 ms | −85.6% |
| Medium statements | 0.57 ms | 0.11 ms | −80.5% |
| Large statements | 0.63 ms | 0.15 ms | −75.6% |
| Web server example | 0.61 ms | 0.10 ms | −83.8% |
| SQLite dashboard example | 0.56 ms | 0.11 ms | −80.9% |
| Webhook relay example | 0.65 ms | 0.10 ms | −84.9% |
| Eight imported modules | 4.16 ms | 1.47 ms | −64.8% |

The phase name includes file reads, import resolution, and parser work outside measured lex/parse intervals. The change removes unnecessary filesystem canonicalization from no-import sources and avoids root-file registration until imports are actually followed.

## Function-free codegen fast path

Codegen previously scanned the AST for function-value uses, seeded function signatures, and ran type-inference passes even when the program defined no `Fn`. Those steps now run only when at least one function exists. Function-bearing programs keep the existing inference path.

The Windows release comparison interleaved seven baseline/candidate pairs, with one warmup, over the same `check` corpus. This baseline includes the import-setup optimization above; the candidate adds the function-free fast path.

| Workload without functions | Type-inference phase | Total codegen phase |
|---|---:|---:|
| Large generated source (2,048 statements) | 0.682 → 0.009 ms (−98.6%) | 3.445 → 2.842 ms (−17.5%) |
| Eight imported modules | 0.370 → 0.005 ms (−98.7%) | 1.878 → 1.469 ms (−21.8%) |
| Medium generated source (256 statements) | 0.114 → 0.003 ms (−97.0%) | 0.734 → 0.642 ms (−12.4%) |
| Web server example | 0.024 → 0.002 ms (−90.0%) | 0.117 → 0.113 ms (−2.9%) |

Small codegen timings are near measurement noise. On the function-bearing script and SQLite examples, total codegen stayed within about 1% of baseline; the fast path is not intended to accelerate inference for programs that declare functions. Raw paired phase samples are reproducible with `python scripts/benchmark_compiler_ab.py --baseline <baseline-llirc> --candidate <candidate-llirc> --pairs 7 --include-examples`.

The same paired run also included a runtime-prefix buffer change: codegen reserves space for the known runtime header prefix and substitutes the standalone header include directly into the output buffer, avoiding a full temporary copy. The `codegen_setup` median fell from 0.069 to 0.057 ms on the large fixture, 0.045 to 0.040 ms on the import fixture, and 0.027 to 0.018 ms on the SQLite example. Since the candidate contains both codegen changes, attribute these setup numbers to the combined change rather than the buffer edit alone. On function-bearing examples total codegen remained within 1%; on the large and import-heavy function-free fixtures it fell 20.6% and 20.0% respectively.

## AST feature census

Codegen used to recursively walk the AST once to detect UI forms, then perform separate full walks to validate worker launches and collect Thread, Serve, and UI callback bodies. A single feature census now records whether those forms exist; validation and specialized collection walks are skipped when the corresponding feature is absent. The existing collectors still handle programs that use those features.

In seven interleaved Windows release `check` pairs, the `symbol_analysis` median changed as follows:

| Workload | Before | After |
|---|---:|---:|
| Medium generated source (256 statements) | 0.103 ms | 0.099 ms (−4.3%) |
| Large generated source (2,048 statements) | 0.714 ms | 0.630 ms (−11.7%) |
| Eight imported modules | 0.420 ms | 0.370 ms (−11.9%) |

On the smaller real examples the phase is only 0.007–0.036 ms and its changes were noisy, including apparent regressions. The total-codegen numbers in this comparison also include the earlier function-free and output-buffer changes, so they do not isolate the feature census. Keep this as a measured reduction in the targeted phase, not a general compiler speed claim. The Linux release build and strict Clippy passed; a Linux paired benchmark was unavailable because the prior baseline executable had already been removed.

## Skip unnecessary local-type reanalysis

Local discovery used to walk every main/function/callback/worker body twice. The second pass exists to resolve collection type widening when operations such as `Push`, `VSet`, or `MSet` interact with `VecNew` or `MapNew`. The feature census now detects those forms. When none occur anywhere in the program, codegen performs one local-discovery pass; when any occur, it retains both passes for every scope.

Seven interleaved Windows release `check` pairs against the immediately preceding build showed these `symbol_analysis` medians:

| Workload | Before | After |
|---|---:|---:|
| Medium generated source (256 statements) | 0.100 ms | 0.089 ms (−11.1%) |
| Large generated source (2,048 statements) | 0.696 ms | 0.502 ms (−27.9%) |
| Eight imported modules | 0.345 ms | 0.277 ms (−19.8%) |

The `analysis` phase fell 7.4%, 24.8%, and 18.1% on those workloads respectively. Smaller examples were noisy; their codegen totals moved by only a few to tens of microseconds in either direction. All Windows benchmark workloads completed successfully. WSL strict Clippy and release build passed, but the WSL paired run was not available because its saved baseline binary was missing.

## Non-retained emission experiment

Replacing per-statement indentation allocations with borrowed static spaces was tested and reverted. Seven paired Windows runs showed a 4.2% lower `lower_emit` median on the large fixture, but an 11-pair repeat showed that fixture 0.7% slower in `lower_emit` and 4.8% slower in total codegen. Other fixture changes also varied by run. The result did not repeat, so the optimization was not kept. The next emission work should address the larger per-statement `String` construction in the lowering API and must preserve generated C exactly.

## Integer-literal assignment emission fast path

`(Set name integer-literal)` previously allocated a padding string, a formatted integer string, a C identifier string, and the final statement string. The common `Int` and `Flt` target cases now write the final statement directly, while all other types and expression forms use the existing lowering path. The `i32::MIN` literal retains its existing C-safe spelling.

The Windows release comparison used nine interleaved pairs and two warmups against the immediately preceding compiler. Median `lower_emit` / total `codegen` times:

| Workload | `lower_emit` | Total codegen |
|---|---:|---:|
| Medium generated source (256 assignments) | 1.066 → 0.637 ms (−40.2%) | 1.393 → 0.940 ms (−32.5%) |
| Large generated source (2,048 assignments) | 4.156 → 2.689 ms (−35.3%) | 5.765 → 4.501 ms (−21.9%) |
| Eight imported modules | 2.096 → 1.511 ms (−27.9%) | 2.953 → 2.387 ms (−19.1%) |

Small real examples were mixed at sub-millisecond scale; the large reductions come from this fixture’s high count of literal assignments and should not be generalized to programs dominated by other opcodes. WSL strict Clippy and release compilation passed, but the Linux paired benchmark could not find its saved baseline executable, so cross-platform performance parity remains unmeasured.

## Floating-literal assignment fast path

The direct-emission approach also handles finite `(Set name float-literal)` assignments to `Flt` variables. It writes Rust's existing `f64` debug spelling into the final statement, preserving the `.0` suffix rule and rejecting non-finite values with the same diagnostic. Other target types and expression forms use the general lowering path. The benchmark corpus now includes a dedicated fixture with 2,048 float-literal assignments.

Paired release `check` runs used the integer-fast-path compiler as the baseline. Windows used nine pairs and two warmups; Ubuntu/WSL used seven pairs and one warmup:

| Platform | Float fixture `lower_emit` | Float fixture total codegen |
|---|---:|---:|
| Windows | 3.046 → 2.017 ms (−33.8%) | 4.332 → 3.083 ms (−28.8%) |
| Ubuntu/WSL | 4.596 → 3.381 ms (−26.4%) | 9.460 → 8.821 ms (−6.8%) |

The gains are concentrated in repeated float-literal assignments; they do not imply faster codegen for every program. All benchmark workloads completed on both platforms, and strict Clippy plus release builds passed.

## Simple integer arithmetic assignment fast path

For `(Set name (+|-|*|/|%) operand operand)` where both operands are integer literals or already-typed `Int` identifiers, lowering now writes the existing checked arithmetic helper call directly into the final assignment statement. It falls back to general expression lowering for nested expressions, dynamic values, other types, and malformed forms. This preserves LLIR's overflow/division helper semantics.

Paired release `check` runs compared against the preceding compiler: Windows used nine pairs and two warmups; Ubuntu/WSL used seven pairs and one warmup.

| Platform | Mixed integer arithmetic fixture `lower_emit` | Fixture total codegen |
|---|---:|---:|
| Windows | 3.005 → 0.715 ms (−76.2%) | 3.621 → 1.284 ms (−64.6%) |
| Ubuntu/WSL | 2.024 → 0.956 ms (−52.7%) | 4.421 → 3.639 ms (−17.7%) |

The dedicated fixture performs 2,048 simple arithmetic assignments across all five integer operators. Unrelated fixture changes were mixed/noisy; treat the result as specific to this pattern. Both platform benchmark corpora, strict Clippy, and release builds passed.

## Simple floating-point arithmetic assignment fast path

For `Flt` assignments whose `+`, `-`, `*`, or `/` operands are finite float literals or already-typed `Flt` identifiers, codegen now writes the final C expression directly. Mixed/dynamic operands, modulo, nested expressions, and other types fall back to the existing lowering path. The benchmark corpus includes 2,048 assignments alternating the four operators.

Nine interleaved Windows release `check` pairs with two warmups, against the preceding compiler, measured the float-arithmetic fixture at **4.304 → 1.400 ms** in `lower_emit` (−67.5%) and **5.003 → 2.048 ms** in total codegen (−59.1%). Other fixtures were mixed and mostly moved by a few hundredths of a millisecond. Windows strict Clippy and release build passed, and a representative program containing all four operators compiled to a native executable. The current WSL environment has no Cargo executable, so this latest change has no Linux build or A/B result yet.

## Emit common assignments into the final C buffer

The simple assignment emitter is shared by `lower_stmt` and the main-program emitter. For top-level assignments covered by the integer/float literal and simple arithmetic fast paths, codegen now appends directly to the final C output instead of allocating a temporary statement string and copying it into that output. Other statement forms retain the normal lowering path.

Seven interleaved Windows release `check` pairs against the preceding compiler measured `lower_emit` / total codegen changes of **−39.0% / −26.7%** on integer arithmetic, **−22.8% / −18.7%** on float arithmetic, and **−13.1% / −4.5%** on the large assignment fixture. Medium was effectively flat (−2.2% lower emission, total codegen within measurement noise). The representative float-arithmetic source compiled to a native executable; Windows formatting, strict Clippy, and release build passed. WSL verification is unavailable because Cargo is missing from the current WSL environment.

## Direct emission in nested statement bodies

The same append helper now handles simple assignments inside `Do`, `If`, loop, UI callback, function, and thread bodies. This avoids materializing a per-statement string in those bodies as well. A new nested arithmetic fixture keeps 2,048 simple integer operations inside one `Do` form.

Eleven interleaved Windows release `check` pairs with two warmups showed the nested fixture's `lower_emit` median fall **30.7%** (1.310 → 0.908 ms) and total codegen fall **22.6%** (2.228 → 1.725 ms). A short seven-pair run showed the same direction. A representative nested program using all five integer operators compiled to a native executable. Top-level fixtures were mostly within measurement noise on the repeat run. WSL verification is unavailable because Cargo is missing from the current WSL environment.

## Verification and limits

- Windows release compiler: 5-run before/after `check` corpus with examples; all workloads passed.
- WSL2 Ubuntu: release build and 5-run `check` corpus with examples passed using a Linux-local Cargo target directory.
- Windows function-free codegen comparison: 7 interleaved baseline/candidate pairs with examples; all workloads passed.
- Windows paired `codegen_setup` measurement: all workloads passed; results are phase-local and the candidate combines the fast path with output-buffer preallocation.
- Windows AST feature census: seven interleaved `check` pairs; the targeted symbol-analysis phase improved on the medium, large, and import fixtures. WSL strict Clippy and release build passed; no WSL A/B was available.
- Windows conditional local-type analysis: seven interleaved `check` pairs; the targeted phase improved on medium, large, and import fixtures, with collection-bearing inputs retaining the prior two-pass behavior. WSL strict Clippy and release build passed; no WSL A/B was available.
- Integer-literal assignment fast path: nine interleaved Windows pairs; WSL paired benchmark unavailable because the saved baseline binary was missing.
- Floating-literal assignment fast path: nine Windows pairs and seven WSL pairs; both benchmark corpora passed.
- Simple integer arithmetic assignment fast path: nine Windows pairs and seven WSL pairs; both benchmark corpora passed.
- Simple floating-point arithmetic assignment fast path: nine Windows pairs; representative native compilation passed. WSL verification is pending because Cargo is unavailable in the current WSL environment.
- Direct-to-output emission: seven Windows pairs, plus representative native compilation; WSL verification unavailable because Cargo is missing from the current WSL environment.
- Direct nested-body emission: eleven Windows pairs plus a representative native compile; WSL verification unavailable because Cargo is missing from the current WSL environment.
- `cargo clippy -p llir-syntax --all-targets -- -D warnings` passed on Windows and WSL2.
- `cargo fmt --all -- --check` and `cargo clippy -p llirc --all-targets -- -D warnings` passed after the codegen change.
- The full workspace test suite was not run for this change.
- This is a phase-local improvement. It does not establish a similar percentage reduction in total native compile-and-link time.
