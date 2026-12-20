# Native Log Analyzer (Reference App #1)

Demonstrates a compact native LLIR CLI combining:
- `std/cli/args.llir` (`cli_opt_or`)
- Streaming integer reduction (`FSumInts`, `--cap=fs`, `64 KiB` stack buffer, `0` B temp heap)
- Tagged-union `Enum` / `Variant` / exhaustive `Match`
- `std/metrics.llir` Prometheus text exposition output

## Build and Run

```sh
llirc examples/log_analyzer/main.llir --fast --cap=fs -o log_analyzer
./log_analyzer --file ints.txt
```

Output format:

```text
# HELP log_analyzer_sum Streaming sum of delimited integers
# TYPE log_analyzer_sum gauge
log_analyzer_sum 42
```

Exit codes: `0` on success, `1` on read/parse/overflow error, `2` on missing `--file`.
