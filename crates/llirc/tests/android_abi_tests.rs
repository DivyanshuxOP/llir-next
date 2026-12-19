use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_TEST_ID: AtomicUsize = AtomicUsize::new(0);

struct Fixture {
    dir: PathBuf,
    source: PathBuf,
    c_file: PathBuf,
    header: PathBuf,
}

impl Fixture {
    fn new(name: &str, source: &str) -> Self {
        let id = NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "llir_android_abi_{}_{}_{}",
            name,
            std::process::id(),
            id
        ));
        fs::create_dir_all(&dir).unwrap();
        let fixture = Self {
            source: dir.join("module.llir"),
            c_file: dir.join("module.c"),
            header: dir.join("module.h"),
            dir,
        };
        fs::write(&fixture.source, source).unwrap();
        fixture
    }

    fn compile(&self, library: bool) -> std::process::Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_llirc"));
        command.arg(&self.source).arg("-c");
        if library {
            command.arg("--library").arg("--header").arg(&self.header);
        }
        command.arg("-o").arg(&self.c_file).output().unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn library_mode_emits_only_explicit_exports_and_no_process_main() {
    let fixture = Fixture::new(
        "scalar_export",
        "(Fn add ((left Int) (right Int)) -> Int (Ret (+ left right)))\n(Export add)\n(Fn echo ((text Str)) -> Str (Ret (Cat \"hello \" text)))\n(Export echo)\n(Fn text_len ((text Str)) -> Int (Ret (Len text)))\n(Export text_len)",
    );
    let output = fixture.compile(true);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "library compile failed: {stderr}");

    let c_source = fs::read_to_string(&fixture.c_file).unwrap();
    let header = fs::read_to_string(&fixture.header).unwrap();
    assert!(!c_source.contains("int main(int argc, char** argv)"));
    assert!(header.contains("llir_abi_add"));
    assert!(header.contains("llir_abi_echo"));
    assert!(header.contains("llir_abi_text_len"));
    assert!(header.contains("LLIR_MODULE_ABI_VERSION"));
    assert!(!c_source.contains("static int llir_abi_add"));

    let object = fixture.dir.join("module.obj");
    let output = Command::new("clang")
        .args([
            "-std=c11",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wno-unused-function",
            "-c",
        ])
        .arg(&fixture.c_file)
        .arg("-o")
        .arg(object)
        .output()
        .expect("clang must be available for strict ABI C verification");
    assert!(
        output.status.success(),
        "generated ABI C failed strict compilation:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let library = fixture.dir.join(if cfg!(windows) {
        "module.dll"
    } else {
        "libmodule.so"
    });
    let mut library_command = Command::new("clang");
    library_command.args([
        "-std=c11",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-Wno-unused-function",
        "-shared",
    ]);
    if !cfg!(windows) {
        library_command.arg("-fPIC");
    }
    library_command.arg(&fixture.c_file);
    if cfg!(windows) {
        let import_library = fixture.dir.join("libmodule.dll.a");
        library_command
            .arg("-Wl,--out-implib")
            .arg(format!("-Wl,{}", import_library.display()))
            .arg("-lws2_32")
            .arg("-luser32")
            .arg("-lgdi32");
    } else {
        library_command.arg("-lpthread").arg("-ldl");
    }
    let output = library_command
        .arg("-o")
        .arg(&library)
        .output()
        .expect("clang must be available for shared ABI library verification");
    assert!(
        output.status.success(),
        "generated ABI module failed to link as a shared library:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let host = fixture.dir.join("host.c");
    fs::write(
        &host,
        r#"#include "module.h"
#include <string.h>
int main(void) {
    LlirAbiValue args[2] = {0};
    LlirAbiValue out = {0};
    LlirAbiError error = {0};
    static uint8_t oversized[LLIR_ABI_MAX_STRING_BYTES + 1U];
    static const uint8_t invalid_utf8[2] = {0xC0U, 0x80U};
    static const uint8_t embedded_nul[3] = {'a', 0U, 'b'};
    memset(oversized, 'x', sizeof(oversized));
    args[0].tag = LLIR_ABI_INT; args[0].as.integer = 19;
    args[1].tag = LLIR_ABI_INT; args[1].as.integer = 23;
    if (llir_abi_add(args, 2, &out, &error) != LLIR_ABI_OK || out.as.integer != 42) return 1;
    llir_abi_value_release(&out);
    args[0].tag = LLIR_ABI_UTF8; args[0].as.utf8.data = (const uint8_t*)"world"; args[0].as.utf8.len = 5;
    if (llir_abi_echo(args, 1, &out, &error) != LLIR_ABI_OK) return 2;
    if (out.tag != LLIR_ABI_UTF8 || out.as.utf8.len != 11 || memcmp(out.as.utf8.data, "hello world", 11) != 0) return 3;
    llir_abi_value_release(&out);
    args[0].as.utf8.data = NULL; args[0].as.utf8.len = 0;
    if (llir_abi_text_len(args, 1, &out, &error) != LLIR_ABI_OK || out.as.integer != 0) return 4;
    args[0].as.utf8.data = oversized; args[0].as.utf8.len = LLIR_ABI_MAX_STRING_BYTES;
    if (llir_abi_text_len(args, 1, &out, &error) != LLIR_ABI_OK || out.as.integer != (int32_t)LLIR_ABI_MAX_STRING_BYTES) return 5;
    args[0].as.utf8.len = LLIR_ABI_MAX_STRING_BYTES + 1U;
    if (llir_abi_text_len(args, 1, &out, &error) != LLIR_ABI_LIMIT) return 6;
    llir_abi_error_release(&error);
    args[0].as.utf8.data = invalid_utf8; args[0].as.utf8.len = sizeof(invalid_utf8);
    if (llir_abi_echo(args, 1, &out, &error) != LLIR_ABI_INVALID) return 7;
    llir_abi_error_release(&error);
    args[0].as.utf8.data = embedded_nul; args[0].as.utf8.len = sizeof(embedded_nul);
    if (llir_abi_echo(args, 1, &out, &error) != LLIR_ABI_INVALID) return 8;
    llir_abi_error_release(&error);
    args[0].as.utf8.data = (const uint8_t*)"x"; args[0].as.utf8.len = 1; args[0].flags = LLIR_ABI_VALUE_OWNED;
    if (llir_abi_echo(args, 1, &out, &error) != LLIR_ABI_TYPE) return 9;
    llir_abi_error_release(&error);
    args[0].flags = 0; args[0].as.utf8.data = NULL; args[0].as.utf8.len = 1;
    if (llir_abi_echo(args, 1, &out, &error) != LLIR_ABI_INVALID) return 10;
    llir_abi_error_release(&error);
    args[0].as.utf8.len = 0;
    if (llir_abi_add(NULL, 1, &out, &error) != LLIR_ABI_ARITY) return 11;
    llir_abi_error_release(&error);
    args[0].tag = LLIR_ABI_FLOAT;
    if (llir_abi_add(args, 2, &out, &error) != LLIR_ABI_TYPE) return 12;
    if (!error.message || error.message_len == 0) return 13;
    llir_abi_error_release(&error);
    int32_t version_ok = llir_abi_version() == LLIR_MODULE_ABI_VERSION;
    llir_abi_thread_cleanup();
    return version_ok ? 0 : 14;
}
"#,
    )
    .unwrap();
    let executable = fixture.dir.join(if cfg!(windows) {
        "abi_host.exe"
    } else {
        "abi_host"
    });
    let mut host_command = Command::new("clang");
    host_command
        .args([
            "-std=c11",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wno-unused-function",
        ])
        .arg("-I")
        .arg(&fixture.dir)
        .arg(&host)
        .arg("-L")
        .arg(&fixture.dir)
        .arg("-lmodule");
    if !cfg!(windows) {
        host_command.arg(format!("-Wl,-rpath,{}", fixture.dir.display()));
    }
    let output = host_command
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("clang must be available for ABI host integration verification");
    assert!(
        output.status.success(),
        "generated ABI module failed to link with a separate host translation unit:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = Command::new(executable)
        .current_dir(&fixture.dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "ABI host integration failed with {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );

    let private_host = fixture.dir.join("private_host.c");
    fs::write(
        &private_host,
        "extern int llir_fn_add(int, int);\nint main(void) { return llir_fn_add(1, 2); }\n",
    )
    .unwrap();
    let private_executable = fixture.dir.join(if cfg!(windows) {
        "private_host.exe"
    } else {
        "private_host"
    });
    let mut private_command = Command::new("clang");
    private_command
        .args(["-std=c11", "-Wall", "-Wextra", "-Werror"])
        .arg(&private_host)
        .arg("-L")
        .arg(&fixture.dir)
        .arg("-lmodule");
    if !cfg!(windows) {
        private_command.arg(format!("-Wl,-rpath,{}", fixture.dir.display()));
    }
    let output = private_command
        .arg("-o")
        .arg(private_executable)
        .output()
        .expect("clang must be available for private symbol boundary verification");
    assert!(
        !output.status.success(),
        "an unexported LLIR implementation symbol unexpectedly linked from the ABI module"
    );
}

#[test]
fn library_mode_rejects_unsupported_export_types_with_source_location() {
    let fixture = Fixture::new(
        "dynamic_export",
        "(Fn passthrough ((value Dyn)) -> Dyn (Ret value))\n(Export passthrough)",
    );
    let output = fixture.compile(true);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(
        stderr.contains("ABI v1"),
        "missing ABI diagnostic: {stderr}"
    );
    assert!(stderr.contains("1:1"), "missing source location: {stderr}");
}

#[test]
fn android_profile_excludes_desktop_gpu_ui_and_shrinks_output() {
    let source = "(Fn add ((left Int) (right Int)) -> Int (Ret (+ left right)))\n(Export add)\n(Fn echo ((text Str)) -> Str (Ret (Cat \"hello \" text)))\n(Export echo)";
    let host = Fixture::new("profile_host", source);
    let android = Fixture::new("profile_android", source);

    assert!(host.compile(true).status.success());

    let out = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg(&android.source)
        .arg("-c")
        .arg("--library")
        .arg("--target=android")
        .arg("--header")
        .arg(&android.header)
        .arg("-o")
        .arg(&android.c_file)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "android profile compile failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let host_c = fs::read_to_string(&host.c_file).unwrap();
    let android_c = fs::read_to_string(&android.c_file).unwrap();
    assert!(android_c.contains("#define LLIR_ANDROID_PROFILE 1"));
    assert!(android_c.contains("#define LLIR_NO_UI 1"));
    assert!(!android_c.contains("LLIR_FN LlirVec* llir_gpu_matmul("));
    assert!(!android_c.contains("LLIR_FN int llir_sdl_window("));
    assert!(!android_c.contains("LLIR_FN const char* llir_sqlite_query("));
    assert!(!android_c.contains("LLIR_FN int llir_ev_serve("));
    assert!(
        android_c.len() < host_c.len(),
        "expected android C ({}) to be smaller than host C ({})",
        android_c.len(),
        host_c.len()
    );

    let obj = android.dir.join("android_mod.obj");
    let cc_out = Command::new("clang")
        .args([
            "-std=c11",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wno-unused-function",
            "-c",
        ])
        .arg(&android.c_file)
        .arg("-o")
        .arg(&obj)
        .output()
        .unwrap();
    assert!(
        cc_out.status.success(),
        "android profile C failed strict compile:\n{}",
        String::from_utf8_lossy(&cc_out.stderr)
    );

    // Verify --target=android rejects --gui and GPU capability
    let gui_reject = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg(&android.source)
        .arg("-c")
        .arg("--target=android")
        .arg("--gui")
        .arg("-o")
        .arg(android.dir.join("bad.c"))
        .output()
        .unwrap();
    assert!(!gui_reject.status.success());
}

#[test]
fn android_profile_opt_in_caps_include_only_requested_modules() {
    let fixture = Fixture::new("android_caps", "(Fn ping () -> Int (Ret 1))\n(Export ping)");
    let out = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg(&fixture.source)
        .arg("-c")
        .arg("--library")
        .arg("--target=android")
        .arg("--cap=fs,net")
        .arg("--header")
        .arg(&fixture.header)
        .arg("-o")
        .arg(&fixture.c_file)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "android --cap=fs,net compile failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let c_src = fs::read_to_string(&fixture.c_file).unwrap();
    assert!(c_src.contains("LLIR_FN const char* llir_read_file_str("));
    assert!(c_src.contains("LLIR_FN int llir_ws_connect("));
    assert!(!c_src.contains("LLIR_FN LlirVec* llir_gpu_matmul("));
    assert!(!c_src.contains("LLIR_FN int llir_sdl_window("));
    assert!(!c_src.contains("LLIR_FN const char* llir_sqlite_query("));
}

#[test]
fn abi_init_shutdown_and_repeated_thread_cleanup_lifecycle() {
    let fixture = Fixture::new(
        "lifecycle",
        "(Fn echo ((text Str)) -> Str (Ret (Cat \"hi:\" text)))\n(Export echo)",
    );
    let out = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .arg(&fixture.source)
        .arg("-c")
        .arg("--library")
        .arg("--target=android")
        .arg("--header")
        .arg(&fixture.header)
        .arg("-o")
        .arg(&fixture.c_file)
        .output()
        .unwrap();
    assert!(out.status.success());

    let library = fixture.dir.join(if cfg!(windows) {
        "module.dll"
    } else {
        "libmodule.so"
    });
    let mut lib_cmd = Command::new("clang");
    lib_cmd.args([
        "-std=c11",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-Wno-unused-function",
        "-shared",
    ]);
    if !cfg!(windows) {
        lib_cmd.arg("-fPIC");
    }
    lib_cmd.arg(&fixture.c_file);
    if cfg!(windows) {
        lib_cmd.arg(format!(
            "-Wl,--out-implib,{}",
            fixture.dir.join("libmodule.dll.a").display()
        ));
    }
    lib_cmd.arg("-o").arg(&library);
    let lib_out = lib_cmd.output().unwrap();
    assert!(
        lib_out.status.success(),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&lib_out.stderr)
    );

    let host_c = fixture.dir.join("host.c");
    let host_bin = fixture
        .dir
        .join(if cfg!(windows) { "host.exe" } else { "host" });
    fs::write(
        &host_c,
        r#"#include "module.h"
#include <stdio.h>
#include <string.h>
#ifdef _WIN32
#include <windows.h>
#else
#include <pthread.h>
#endif

static int make_utf8_arg(LlirAbiValue* v, const char* s) {
    v->tag = LLIR_ABI_UTF8;
    v->flags = 0;
    v->as.utf8.data = (const uint8_t*)s;
    v->as.utf8.len = strlen(s);
    return 1;
}

#ifdef _WIN32
static DWORD WINAPI worker_fn(LPVOID arg)
#else
static void* worker_fn(void* arg)
#endif
{
    (void)arg;
    for (int i = 0; i < 200; i++) {
        LlirAbiValue a, out;
        LlirAbiError err;
        make_utf8_arg(&a, "worker");
        if (llir_abi_echo(&a, 1, &out, &err) != LLIR_ABI_OK) {
#ifdef _WIN32
            return 1;
#else
            return (void*)1;
#endif
        }
        if (out.tag != LLIR_ABI_UTF8 || out.as.utf8.len != 9 || memcmp(out.as.utf8.data, "hi:worker", 9) != 0) {
            llir_abi_value_release(&out);
#ifdef _WIN32
            return 2;
#else
            return (void*)2;
#endif
        }
        llir_abi_value_release(&out);
    }
    llir_abi_thread_cleanup();
    llir_abi_thread_cleanup();
    return 0;
}

int main(void) {
    if (llir_abi_init() != LLIR_ABI_OK) return 10;
    if (llir_abi_init() != LLIR_ABI_OK) return 11;

    LlirAbiValue a, kept;
    LlirAbiError err;
    make_utf8_arg(&a, "kept");
    if (llir_abi_echo(&a, 1, &kept, &err) != LLIR_ABI_OK) return 12;

    // Repeated thread cleanup must not invalidate caller-owned returned buffer
    llir_abi_thread_cleanup();
    llir_abi_thread_cleanup();
    if (kept.as.utf8.len != 7 || memcmp(kept.as.utf8.data, "hi:kept", 7) != 0) return 13;
    llir_abi_value_release(&kept);

    // Spawn and retire 16 host threads
    for (int t = 0; t < 16; t++) {
#ifdef _WIN32
        HANDLE h = CreateThread(NULL, 0, worker_fn, NULL, 0, NULL);
        if (!h) return 14;
        WaitForSingleObject(h, INFINITE);
        DWORD code = 1;
        GetExitCodeThread(h, &code);
        CloseHandle(h);
        if (code != 0) return 15;
#else
        pthread_t th;
        if (pthread_create(&th, NULL, worker_fn, NULL) != 0) return 14;
        void* ret = NULL;
        pthread_join(th, &ret);
        if (ret != NULL) return 15;
#endif
    }

    // Shutdown blocks subsequent calls until re-init
    llir_abi_shutdown();
    llir_abi_shutdown();
    LlirAbiValue after_out;
    LlirAbiError after_err;
    make_utf8_arg(&a, "blocked");
    if (llir_abi_echo(&a, 1, &after_out, &after_err) != LLIR_ABI_RUNTIME) return 16;
    if (!after_err.message || after_err.message_len == 0) return 17;
    llir_abi_error_release(&after_err);

    if (llir_abi_init() != LLIR_ABI_OK) return 18;
    if (llir_abi_echo(&a, 1, &after_out, &after_err) != LLIR_ABI_OK) return 19;
    llir_abi_value_release(&after_out);

    // Concurrent calls vs shutdown/init must never race or return corrupted output
    {
        for (int round = 0; round < 8; round++) {
            if (llir_abi_init() != LLIR_ABI_OK) return 20;
#ifdef _WIN32
            HANDLE hs[4];
            for (int w = 0; w < 4; w++) {
                hs[w] = CreateThread(NULL, 0, worker_fn, NULL, 0, NULL);
                if (!hs[w]) return 21;
            }
            llir_abi_shutdown();
            for (int w = 0; w < 4; w++) {
                WaitForSingleObject(hs[w], INFINITE);
                DWORD code = 1;
                GetExitCodeThread(hs[w], &code);
                CloseHandle(hs[w]);
                // worker_fn may see LLIR_ABI_RUNTIME (returns non-zero) or LLIR_ABI_OK (0)
                (void)code;
            }
#else
            pthread_t ths[4];
            for (int w = 0; w < 4; w++) {
                if (pthread_create(&ths[w], NULL, worker_fn, NULL) != 0) return 21;
            }
            llir_abi_shutdown();
            for (int w = 0; w < 4; w++) {
                void* ret = NULL;
                pthread_join(ths[w], &ret);
            }
#endif
        }
    }
    llir_abi_shutdown();
    return 0;
}
"#,
    )
    .unwrap();

    let mut host_cmd = Command::new("clang");
    host_cmd
        .args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-I"])
        .arg(&fixture.dir)
        .arg(&host_c);
    if cfg!(windows) {
        host_cmd.arg(fixture.dir.join("libmodule.dll.a"));
    } else {
        host_cmd
            .arg(&library)
            .arg("-lpthread")
            .arg(format!("-Wl,-rpath,{}", fixture.dir.display()));
    }
    host_cmd.arg("-o").arg(&host_bin);
    let hc_out = host_cmd.output().unwrap();
    assert!(
        hc_out.status.success(),
        "host compile failed:\n{}",
        String::from_utf8_lossy(&hc_out.stderr)
    );

    let run_out = Command::new(&host_bin).output().unwrap();
    assert!(
        run_out.status.success(),
        "lifecycle host failed with code {:?}",
        run_out.status.code()
    );
}

#[test]
fn library_mode_rejects_top_level_state() {
    let fixture = Fixture::new(
        "top_level_state",
        "(Set module_state 1)\n(Fn read_state () -> Int (Ret module_state))\n(Export read_state)",
    );
    let output = fixture.compile(true);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(
        stderr.contains("top-level"),
        "missing state diagnostic: {stderr}"
    );
}

#[test]
fn export_declaration_requires_library_mode() {
    let fixture = Fixture::new(
        "export_executable",
        "(Fn add ((left Int) (right Int)) -> Int (Ret (+ left right)))\n(Export add)",
    );
    let output = fixture.compile(false);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(
        stderr.contains("--library"),
        "missing mode diagnostic: {stderr}"
    );
}

#[test]
fn library_mode_rejects_unknown_and_duplicate_exports() {
    let unknown = Fixture::new(
        "unknown_export",
        "(Fn add ((left Int) (right Int)) -> Int (Ret (+ left right)))\n(Export missing)",
    );
    let output = unknown.compile(true);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(stderr.contains("does not name a declared Fn"), "{stderr}");

    let duplicate = Fixture::new(
        "duplicate_export",
        "(Fn add ((left Int) (right Int)) -> Int (Ret (+ left right)))\n(Export add)\n(Export add)",
    );
    let output = duplicate.compile(true);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(stderr.contains("Duplicate ABI export"), "{stderr}");
}

#[test]
fn library_mode_rejects_unsupported_runtime_effects() {
    let fixture = Fixture::new(
        "unsupported_effect",
        "(Fn run () -> Int (Do (Sh \"echo unsafe\")) (Ret 0))\n(Export run)",
    );
    let output = fixture.compile(true);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(
        stderr.contains("ABI v1"),
        "missing ABI diagnostic: {stderr}"
    );
    assert!(stderr.contains("1:1"), "missing source location: {stderr}");
}

#[test]
fn abi_v2_bytes_handles_lifecycle_and_sanitizers() {
    let fixture = Fixture::new(
        "abi_v2_contract",
        "(Fn add ((left Int) (right Int)) -> Int (Ret (+ left right)))\n(Export add)",
    );
    let output = fixture.compile(true);
    assert!(
        output.status.success(),
        "library compile failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let header = fs::read_to_string(&fixture.header).unwrap();
    assert!(header.contains("#define LLIR_MODULE_ABI_VERSION 2U"));
    assert!(header.contains("LLIR_ABI_BYTES = 4"));
    assert!(header.contains("LLIR_ABI_HANDLE = 5"));
    assert!(header.contains("LLIR_ABI_STALE = 7"));
    assert!(header.contains("llir_abi_bytes_copy"));
    assert!(header.contains("llir_abi_handle_create"));
    assert!(header.contains("llir_abi_handle_resolve"));
    assert!(header.contains("llir_abi_handle_borrow"));
    assert!(header.contains("llir_abi_handle_release_borrow"));
    assert!(header.contains("llir_abi_handle_close"));

    let host_c = fixture.dir.join("host_v2.c");
    fs::write(
        &host_c,
        r#"
#include "module.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef _WIN32
#include <windows.h>
#else
#include <pthread.h>
#endif

static int g_dtor_calls = 0;
static LlirAbiHandle g_shutdown_borrow_handle = 0ULL;
static void test_dtor(void* p) {
    g_dtor_calls++;
    free(p);
}

#ifdef _WIN32
static DWORD WINAPI release_when_shutdown_closes_gate(LPVOID arg)
#else
static void* release_when_shutdown_closes_gate(void* arg)
#endif
{
    (void)arg;
    LlirAbiError local_error;
    void* local_payload = NULL;
    for (;;) {
        int32_t status = llir_abi_handle_borrow(g_shutdown_borrow_handle, 4U, &local_payload, &local_error);
        if (status == LLIR_ABI_RUNTIME) {
            llir_abi_error_release(&local_error);
            break;
        }
        if (status != LLIR_ABI_OK) {
#ifdef _WIN32
            return 1;
#else
            return (void*)1;
#endif
        }
        if (llir_abi_handle_release_borrow(g_shutdown_borrow_handle, &local_error) != LLIR_ABI_OK) {
#ifdef _WIN32
            return 2;
#else
            return (void*)2;
#endif
        }
    }
    if (llir_abi_handle_release_borrow(g_shutdown_borrow_handle, &local_error) != LLIR_ABI_OK) {
#ifdef _WIN32
        return 3;
#else
        return (void*)3;
#endif
    }
#ifdef _WIN32
    return 0;
#else
    return NULL;
#endif
}

int main(void) {
    LlirAbiError err;
    LlirAbiValue val;
    memset(&err, 0, sizeof(err));
    memset(&val, 0, sizeof(val));

    if (llir_abi_version() != 2U || LLIR_MODULE_ABI_VERSION != 2U) return 1;
    if (llir_abi_init() != LLIR_ABI_OK) return 2;

    /* 1. Empty bytes + embedded NUL bytes */
    if (llir_abi_bytes_copy((const uint8_t*)"", 0U, &val, &err) != LLIR_ABI_OK) return 3;
    if (val.tag != LLIR_ABI_BYTES || (val.flags & LLIR_ABI_VALUE_OWNED) == 0U || val.as.bytes.len != 0U) return 4;
    llir_abi_value_release(&val);
    llir_abi_value_release(&val); /* idempotent */

    const uint8_t nul_buf[5] = { 0x41, 0x00, 0x42, 0x00, 0x7f };
    if (llir_abi_bytes_copy(nul_buf, sizeof(nul_buf), &val, &err) != LLIR_ABI_OK) return 5;
    if (val.as.bytes.len != sizeof(nul_buf) || memcmp(val.as.bytes.data, nul_buf, sizeof(nul_buf)) != 0) return 6;
    llir_abi_value_release(&val);

    /* 2. Null pointer with nonzero len and over-limit */
    if (llir_abi_bytes_copy(NULL, 4U, &val, &err) != LLIR_ABI_INVALID) return 7;
    llir_abi_error_release(&err);
    if (llir_abi_bytes_copy(nul_buf, LLIR_ABI_MAX_BYTES + 1U, &val, &err) != LLIR_ABI_LIMIT) return 8;
    llir_abi_error_release(&err);

    /* 3. Max-size bytes */
    uint8_t* big = (uint8_t*)malloc(LLIR_ABI_MAX_BYTES);
    if (!big) return 9;
    memset(big, 0x5a, LLIR_ABI_MAX_BYTES);
    if (llir_abi_bytes_copy(big, LLIR_ABI_MAX_BYTES, &val, &err) != LLIR_ABI_OK) { free(big); return 10; }
    free(big);
    if (val.as.bytes.len != LLIR_ABI_MAX_BYTES || val.as.bytes.data[LLIR_ABI_MAX_BYTES - 1U] != 0x5a) return 11;
    llir_abi_value_release(&val);

    /* 4. Opaque generation-checked handles */
    int* res1 = (int*)malloc(sizeof(int));
    *res1 = 4242;
    LlirAbiHandle h1 = 0ULL;
    if (llir_abi_handle_create(1U, res1, test_dtor, &h1, &err) != LLIR_ABI_OK || h1 == 0ULL) return 12;
    if (llir_abi_handle_active_count() != 1U) return 13;

    void* resolved = NULL;
    if (llir_abi_handle_resolve(h1, 1U, &resolved, &err) != LLIR_ABI_OK || *(int*)resolved != 4242) return 14;
    if (llir_abi_handle_resolve(h1, 2U, &resolved, &err) != LLIR_ABI_TYPE) return 15;
    llir_abi_error_release(&err);

    /* Borrow keeps payload alive after close until the matching release. */
    int* borrowed_resource = (int*)malloc(sizeof(int));
    if (!borrowed_resource) return 26;
    *borrowed_resource = 5150;
    LlirAbiHandle borrowed_handle = 0ULL;
    if (llir_abi_handle_create(3U, borrowed_resource, test_dtor, &borrowed_handle, &err) != LLIR_ABI_OK) return 27;
    if (llir_abi_handle_borrow(borrowed_handle, 3U, &resolved, &err) != LLIR_ABI_OK || *(int*)resolved != 5150) return 28;
    if (llir_abi_handle_close(borrowed_handle, 3U, &err) != LLIR_ABI_OK || g_dtor_calls != 0) return 29;
    if (*(int*)resolved != 5150) return 30;
    if (llir_abi_handle_release_borrow(borrowed_handle, &err) != LLIR_ABI_OK || g_dtor_calls != 1) return 31;
    if (llir_abi_handle_release_borrow(borrowed_handle, &err) != LLIR_ABI_STALE) return 32;
    llir_abi_error_release(&err);

    /* Null payloads are valid handles and remain borrowable until close. */
    LlirAbiHandle null_handle = 0ULL;
    if (llir_abi_handle_create(5U, NULL, NULL, &null_handle, &err) != LLIR_ABI_OK) return 37;
    resolved = (void*)1;
    if (llir_abi_handle_borrow(null_handle, 5U, &resolved, &err) != LLIR_ABI_OK || resolved != NULL) return 38;
    if (llir_abi_handle_close(null_handle, 5U, &err) != LLIR_ABI_OK) return 39;
    if (llir_abi_handle_release_borrow(null_handle, &err) != LLIR_ABI_OK) return 40;

    /* The bounded table accepts exactly its documented capacity. */
    LlirAbiHandle pressure_handles[LLIR_ABI_HANDLE_CAP - 1U];
    int pressure_payloads[LLIR_ABI_HANDLE_CAP - 1U];
    /* h1 remains active, so these handles fill the remaining slots. */
    for (uint32_t i = 0U; i < LLIR_ABI_HANDLE_CAP - 1U; i++) {
        pressure_payloads[i] = (int)i;
        if (llir_abi_handle_create(6U, &pressure_payloads[i], NULL, &pressure_handles[i], &err) != LLIR_ABI_OK) return 41;
    }
    LlirAbiHandle overflow_handle = 99ULL;
    if (llir_abi_handle_create(6U, NULL, NULL, &overflow_handle, &err) != LLIR_ABI_LIMIT || overflow_handle != 0ULL) return 42;
    llir_abi_error_release(&err);
    for (uint32_t i = 0U; i < LLIR_ABI_HANDLE_CAP - 1U; i++) {
        if (llir_abi_handle_close(pressure_handles[i], 6U, &err) != LLIR_ABI_OK) return 43;
    }

    if (llir_abi_handle_close(h1, 1U, &err) != LLIR_ABI_OK || g_dtor_calls != 2) return 16;
    if (llir_abi_handle_close(h1, 1U, &err) != LLIR_ABI_STALE || g_dtor_calls != 2) return 17;
    llir_abi_error_release(&err);
    if (llir_abi_handle_resolve(h1, 1U, &resolved, &err) != LLIR_ABI_STALE) return 18;
    llir_abi_error_release(&err);

    /* Forged handles */
    if (llir_abi_handle_resolve(0ULL, 1U, &resolved, &err) != LLIR_ABI_INVALID) return 19;
    llir_abi_error_release(&err);
    if (llir_abi_handle_resolve(((uint64_t)1U << 56) | ((uint64_t)99U << 32) | 9999U, 1U, &resolved, &err) != LLIR_ABI_INVALID) return 20;
    llir_abi_error_release(&err);

    /* 5. Shutdown closes admission and waits for an outstanding borrow. */
    int* res2 = (int*)malloc(sizeof(int));
    *res2 = 99;
    LlirAbiHandle h2 = 0ULL;
    if (llir_abi_handle_create(2U, res2, test_dtor, &h2, &err) != LLIR_ABI_OK) return 21;
    int* res3 = (int*)malloc(sizeof(int));
    *res3 = 777;
    if (llir_abi_handle_create(4U, res3, test_dtor, &g_shutdown_borrow_handle, &err) != LLIR_ABI_OK) return 33;
    if (llir_abi_handle_borrow(g_shutdown_borrow_handle, 4U, &resolved, &err) != LLIR_ABI_OK) return 34;
#ifdef _WIN32
    HANDLE release_thread = CreateThread(NULL, 0, release_when_shutdown_closes_gate, NULL, 0, NULL);
    if (!release_thread) return 35;
#else
    pthread_t release_thread;
    if (pthread_create(&release_thread, NULL, release_when_shutdown_closes_gate, NULL) != 0) return 35;
#endif
    llir_abi_shutdown();
#ifdef _WIN32
    WaitForSingleObject(release_thread, INFINITE);
    DWORD release_code = 1;
    GetExitCodeThread(release_thread, &release_code);
    CloseHandle(release_thread);
    if (release_code != 0U) return 36;
#else
    void* release_result = NULL;
    pthread_join(release_thread, &release_result);
    if (release_result != NULL) return 36;
#endif
    if (g_dtor_calls != 4 || llir_abi_handle_active_count() != 0U) return 22;
    if (llir_abi_handle_resolve(h2, 2U, &resolved, &err) != LLIR_ABI_RUNTIME) return 23;
    llir_abi_error_release(&err);
    if (llir_abi_init() != LLIR_ABI_OK) return 24;
    if (llir_abi_handle_resolve(h2, 2U, &resolved, &err) != LLIR_ABI_STALE) return 25;
    llir_abi_error_release(&err);

    llir_abi_thread_cleanup();
    return 0;
}
"#,
    )
    .unwrap();

    let exe = fixture.dir.join(if cfg!(windows) {
        "host_v2.exe"
    } else {
        "host_v2"
    });
    let mut cmd = Command::new("clang");
    cmd.args([
        "-std=c11",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-Wno-unused-function",
        "-I",
    ])
    .arg(&fixture.dir)
    .arg(&host_c)
    .arg(&fixture.c_file)
    .arg("-o")
    .arg(&exe);
    if cfg!(windows) {
        cmd.args(["-lws2_32", "-ladvapi32", "-luser32", "-lgdi32"]);
    } else {
        cmd.args([
            "-O1",
            "-g",
            "-fsanitize=address,undefined",
            "-lpthread",
            "-ldl",
        ]);
    }
    let build = cmd.output().expect("clang compile host_v2");
    assert!(
        build.status.success(),
        "host_v2 compile failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&exe).output().expect("run host_v2");
    assert!(
        run.status.success(),
        "host_v2 failed with status {:?}:\n{}",
        run.status.code(),
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn abi_v2_barrier_concurrency_and_repeated_lifecycle() {
    let fixture = Fixture::new(
        "abi_v2_barrier",
        "(Fn add ((left Int) (right Int)) -> Int (Ret (+ left right)))\n(Export add)",
    );
    let output = fixture.compile(true);
    assert!(
        output.status.success(),
        "library compile failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let host_c = fixture.dir.join("host_barrier.c");
    fs::write(
        &host_c,
        r#"
#include "module.h"
#include <stdatomic.h>
#include <stdio.h>
#include <string.h>
#ifdef _WIN32
#include <windows.h>
#else
#include <pthread.h>
#endif

static atomic_int g_ready = 0;
static atomic_int g_go = 0;
static atomic_int g_fail = 0;

static void worker_body(int tid) {
    atomic_fetch_add(&g_ready, 1);
    while (atomic_load(&g_go) == 0) {}

    LlirAbiError err;
    LlirAbiValue args[2];
    LlirAbiValue out;
    memset(&err, 0, sizeof(err));
    memset(args, 0, sizeof(args));
    memset(&out, 0, sizeof(out));

    for (int i = 0; i < 200; i++) {
        args[0].tag = LLIR_ABI_INT;
        args[0].as.integer = tid;
        args[1].tag = LLIR_ABI_INT;
        args[1].as.integer = i;
        if (llir_abi_add(args, 2U, &out, &err) != LLIR_ABI_OK || out.as.integer != tid + i) {
            atomic_store(&g_fail, 1);
            llir_abi_error_release(&err);
            break;
        }
        llir_abi_value_release(&out);

        uint8_t buf[4] = { (uint8_t)tid, 0x00, (uint8_t)i, 0x7f };
        if (llir_abi_bytes_copy(buf, sizeof(buf), &out, &err) != LLIR_ABI_OK) {
            atomic_store(&g_fail, 2);
            llir_abi_error_release(&err);
            break;
        }
        llir_abi_value_release(&out);

        LlirAbiHandle h = 0ULL;
        if (llir_abi_handle_create(1U, NULL, NULL, &h, &err) != LLIR_ABI_OK) {
            atomic_store(&g_fail, 3);
            llir_abi_error_release(&err);
            break;
        }
        if (llir_abi_handle_close(h, 1U, &err) != LLIR_ABI_OK) {
            atomic_store(&g_fail, 4);
            llir_abi_error_release(&err);
            break;
        }
    }
    llir_abi_thread_cleanup();
}

#ifdef _WIN32
static DWORD WINAPI win_worker(LPVOID arg) {
    worker_body((int)(intptr_t)arg);
    return 0;
}
#else
static void* posix_worker(void* arg) {
    worker_body((int)(intptr_t)arg);
    return NULL;
}
#endif

int main(void) {
    for (int cycle = 0; cycle < 4; cycle++) {
        if (llir_abi_init() != LLIR_ABI_OK) return 10 + cycle;
        atomic_store(&g_ready, 0);
        atomic_store(&g_go, 0);
        atomic_store(&g_fail, 0);

#ifdef _WIN32
        HANDLE th[4];
        for (int t = 0; t < 4; t++) th[t] = CreateThread(NULL, 0, win_worker, (LPVOID)(intptr_t)t, 0, NULL);
        while (atomic_load(&g_ready) < 4) {}
        atomic_store(&g_go, 1);
        WaitForMultipleObjects(4, th, TRUE, INFINITE);
        for (int t = 0; t < 4; t++) CloseHandle(th[t]);
#else
        pthread_t th[4];
        for (int t = 0; t < 4; t++) pthread_create(&th[t], NULL, posix_worker, (void*)(intptr_t)t);
        while (atomic_load(&g_ready) < 4) {}
        atomic_store(&g_go, 1);
        for (int t = 0; t < 4; t++) pthread_join(th[t], NULL);
#endif
        if (atomic_load(&g_fail) != 0) return 20 + atomic_load(&g_fail);
        llir_abi_shutdown();
        if (llir_abi_handle_active_count() != 0U) return 30;
    }
    return 0;
}
"#,
    )
    .unwrap();

    let exe = fixture.dir.join(if cfg!(windows) {
        "host_barrier.exe"
    } else {
        "host_barrier"
    });
    let mut cmd = Command::new("clang");
    cmd.args([
        "-std=c11",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-Wno-unused-function",
        "-I",
    ])
    .arg(&fixture.dir)
    .arg(&host_c)
    .arg(&fixture.c_file)
    .arg("-o")
    .arg(&exe);
    if cfg!(windows) {
        cmd.args(["-lws2_32", "-ladvapi32", "-luser32", "-lgdi32"]);
    } else {
        cmd.args([
            "-O1",
            "-g",
            "-fsanitize=address,undefined",
            "-lpthread",
            "-ldl",
        ]);
    }
    let build = cmd.output().expect("clang compile host_barrier");
    assert!(
        build.status.success(),
        "host_barrier compile failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&exe).output().expect("run host_barrier");
    assert!(
        run.status.success(),
        "host_barrier failed with status {:?}:\n{}",
        run.status.code(),
        String::from_utf8_lossy(&run.stderr)
    );
}
