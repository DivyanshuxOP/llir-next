# Parser allocation and peak-memory reductions — 2026-12-12

## Changes

Two behavior-preserving changes reduce parser storage:

1. `parse_with_imports_rec` returns the parsed AST and spans directly when a source has no top-level imports, avoiding reconstruction of the top-level vectors.
2. Parser-internal token spans use two `u32` coordinates. The parser already caps source/import bytes at 16 MiB, so these coordinates cannot overflow. Public `Span` and `tokenize_with_spans` retain `usize` coordinates; spans are widened when building the public span tree.
3. Normal parsing now lexes tokens on demand and keeps only one lookahead token, rather than retaining a complete token vector while the AST and span tree are built. The explicitly timed parser path keeps eager tokenization so its separate lex and parse timings remain available. After a syntax error, the streaming path drains the remaining lexer to preserve lexical-error and token-limit precedence.

The benchmark corpus uses the same span-aware `parse_with_imports` path as the compiler: a generated 2 MB source, `examples/web_starter/main.llir`, `examples/discord_bot.llir`, and `std/discord.llir`. The A/B harness swaps both parser and lexer sources and runs the copied projects from a temporary directory.

## Five-pair allocation A/B

WSL2 allocator medians; Windows results were within 0.5 percentage point. “Peak live” is the benchmark allocator's requested-byte high-water mark, not OS RSS. These compare the combined candidate with the committed parser.

| Fixture | Requested bytes, before → after | Change | Peak live bytes, before → after | Change |
|---|---:|---:|---:|---:|
| Generated 2 MB forms | 35,819,372 → 18,518,349 | −48.3% | 19,250,796 → 12,959,341 | −32.7% |
| Web starter + imports | 1,630,783 → 711,830 | −56.4% | 560,832 → 542,680 | −3.2% |
| Discord bot + imports | 1,812,876 → 898,009 | −50.5% | 1,084,549 → 696,133 | −35.8% |
| Discord stdlib | 1,536,340 → 731,957 | −52.4% | 997,652 → 604,397 | −39.4% |

Allocation calls fell by 44, 130, 41, and 24 respectively. Peak live requested allocation fell substantially for the large generated and Discord inputs; the web starter's peak fell 3.2%.

## Timing A/B

Five interleaved release-mode pairs produced mixed results:

| Fixture | Windows change | WSL2 Linux-local change |
|---|---:|---:|
| Generated 2 MB forms | −11.5% | +0.1% |
| Web starter + imports | −9.3% | −9.5% |
| Discord bot + imports | −16.4% | −8.6% |
| Discord stdlib | −20.1% | −11.0% |

Timing improved on the three real-source fixtures on both platforms. The 2 MB synthetic WSL2 result was neutral, and absolute times are small. Treat these as results for the named parser fixtures, not as a general compiler-speed claim. The Linux-local A/B copies were placed under `/tmp`; the initial copy from the Windows-mounted checkout was outside timed runs.

## Verification and limits

- Windows and WSL2: five-pair parser throughput and allocation A/B runs completed successfully.
- `cargo fmt --all -- --check` passed.
- The full workspace test suite was not run for this change.
- The allocator benchmark measures requested allocations and their high-water mark. It does not establish process RSS or total compiler peak memory.
