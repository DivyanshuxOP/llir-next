# LLIR Fuzzing Harnesses (libFuzzer + ASan + UBSan)

Build and run with `clang` (Linux/macOS or LLVM-MinGW with libFuzzer):

```bash
# HTTP/1.1 request parser fuzzer
clang -g -O1 -std=c11 -fsanitize=fuzzer,address,undefined \
  -Wno-unused-function fuzz/fuzz_http_parse.c -o fuzz_http_parse
./fuzz_http_parse -max_len=16384 -max_total_time=60

# JSON / CSV / Regex fuzzer
clang -g -O1 -std=c11 -fsanitize=fuzzer,address,undefined \
  -Wno-unused-function fuzz/fuzz_json_csv_regex.c -o fuzz_json_csv_regex
./fuzz_json_csv_regex -max_len=16384 -max_total_time=60
```
