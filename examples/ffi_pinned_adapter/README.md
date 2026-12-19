# Pinned Third-Party Native Library Example (Gate 4)

Demonstrates calling a pinned (`1.0.0`) native C library via `--cap=ffi` and a narrow typed LLIR wrapper without enlarging non-FFI executables.

## Build and Run (Windows / Linux)

```sh
clang -shared -O2 examples/ffi_pinned_adapter/adapter_v1.c -o examples/ffi_pinned_adapter/libadapter.so
llirc examples/ffi_pinned_adapter/main.llir --cap=ffi -o examples/ffi_pinned_adapter/app
./examples/ffi_pinned_adapter/app
```
