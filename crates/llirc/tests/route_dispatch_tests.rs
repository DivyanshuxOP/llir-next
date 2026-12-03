use llir_syntax::parser::parse;
use llirc::codegen::Compiler;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

fn build_c_asan(c_path: &Path, exe_path: &Path, c_code: &str, opt_flag: &str, asan: bool) {
    fs::create_dir_all("target_route_bench").ok();
    fs::write(c_path, c_code).expect("write C test file");
    let compiler = if cfg!(windows) { "clang" } else { "gcc" };
    let mut cmd = Command::new(compiler);
    cmd.args([
        "-std=c11",
        "-Wall",
        "-Wextra",
        "-Wno-unused-function",
        "-Werror",
        opt_flag,
    ]);
    if asan {
        cmd.args(["-g", "-fsanitize=address,undefined"]);
    }
    cmd.args([c_path.to_str().unwrap(), "-o", exe_path.to_str().unwrap()]);
    if cfg!(windows) {
        cmd.args(["-lws2_32", "-luser32", "-lgdi32"]);
    } else {
        cmd.args(["-lpthread", "-ldl"]);
    }
    let out = cmd.output().expect("run C compiler");
    assert!(
        out.status.success(),
        "C build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn test_route_trie_emits_precompiled_dispatch_not_linear_chain() {
    let src = r#"
        (Serve "127.0.0.1" 8080
            (Route "GET" "/" (Resp 200 "text/plain" "root"))
            (Route "GET" "/users/me" (Resp 200 "text/plain" "me"))
            (Route "GET" "/users/{id}" (Resp 200 "text/plain" (Param "id")))
            (Route "POST" "/items" (Resp 201 "text/plain" "created"))
            (Route "*" "/static/*" (Resp 200 "text/plain" "static")))
    "#;
    let prog = parse(src).unwrap();
    let c_code = Compiler::emit_native_c(&prog).unwrap();
    assert!(
        c_code.contains("switch (_best)"),
        "Expected precompiled switch(_best) dispatch in generated C"
    );
    assert!(
        c_code.contains("switch (_slen_0)"),
        "Expected segment-length switch(_slen_0) trie in generated C"
    );
    assert!(
        !c_code.contains("if (!llir_handled && llir_route_match("),
        "Unexpected linear route if/else chain in generated C"
    );
}

#[test]
fn test_route_trie_exact_compatibility_and_priority() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    // Covers: root, static vs param priority (both orders), wildcards, trailing slash,
    // URL-decoded params, HttpHeader auth check, middleware before routes, and 404 fallback.
    let src = format!(
        r#"
        (Serve "127.0.0.1" {port}
            (Set auth (HttpHeader "Authorization"))
            (If (EqS auth "Bearer secret") (Set auth_ok 1) (Resp 401 "text/plain" "unauth"))
            (Route "GET" "/" (Resp 200 "text/plain" "root"))
            (Route "GET" "/users/me" (Resp 200 "text/plain" "static-me"))
            (Route "GET" "/users/{{id}}" (Resp 200 "text/plain" (Cat "param:" (Param "id"))))
            (Route "GET" "/first/{{slug}}" (Resp 200 "text/plain" (Cat "first-param:" (Param "slug"))))
            (Route "GET" "/first/lit" (Resp 200 "text/plain" "unreachable-lit"))
            (Route "POST" "/users/{{id}}/note" (Resp 201 "text/plain" (Cat "note:" (Param "id"))))
            (Route "*" "/files/*" (Resp 200 "text/plain" "wildcard"))
            (Route "GET" "/exact" (Resp 200 "text/plain" "exact")))
        "#
    );
    let prog = parse(&src).unwrap();
    let exe_path = Path::new(if cfg!(windows) {
        "target_route_bench/test_route_compat.exe"
    } else {
        "target_route_bench/test_route_compat"
    });
    fs::create_dir_all("target_route_bench").ok();
    Compiler::compile_to_binary(&prog, exe_path).expect("compile route compat server");

    let mut child = Command::new(exe_path).spawn().expect("spawn server");
    let addr = format!("127.0.0.1:{}", port);
    let mut ready = false;
    for _ in 0..40 {
        if TcpStream::connect(&addr).is_ok() {
            ready = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(ready, "route compat server failed to start");

    let send = |method: &str, path: &str, auth: Option<&str>| -> String {
        let mut s = TcpStream::connect(&addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(2))).ok();
        let ah = auth
            .map(|v| format!("Authorization: {}\r\n", v))
            .unwrap_or_default();
        let req = format!(
            "{} {} HTTP/1.1\r\nHost: 127.0.0.1\r\n{}Connection: close\r\n\r\n",
            method, path, ah
        );
        s.write_all(req.as_bytes()).unwrap();
        let mut resp = String::new();
        s.read_to_string(&mut resp).unwrap();
        resp
    };

    // Auth middleware before routes
    assert!(send("GET", "/", None).contains("401 Unauthorized"));
    // Root
    assert!(send("GET", "/", Some("Bearer secret")).ends_with("root"));
    // Static before param
    assert!(send("GET", "/users/me", Some("Bearer secret")).ends_with("static-me"));
    // Param + URL decoding
    assert!(send("GET", "/users/a%20b", Some("Bearer secret")).ends_with("param:a b"));
    // Param before static preserves first-match-wins!
    assert!(send("GET", "/first/lit", Some("Bearer secret")).ends_with("first-param:lit"));
    // Method dispatch + nested param
    assert!(send("POST", "/users/42/note", Some("Bearer secret")).contains("201 Created"));
    assert!(send("POST", "/users/42/note", Some("Bearer secret")).ends_with("note:42"));
    assert!(send("GET", "/users/42/note", Some("Bearer secret")).contains("404 Not Found"));
    // Trailing slash parity: /exact/ does NOT match /exact; /files does NOT match /files/*; /files/ DOES match /files/*
    assert!(send("GET", "/exact", Some("Bearer secret")).ends_with("exact"));
    assert!(send("GET", "/exact/", Some("Bearer secret")).contains("404 Not Found"));
    assert!(send("GET", "/files", Some("Bearer secret")).contains("404 Not Found"));
    assert!(send("GET", "/files/", Some("Bearer secret")).ends_with("wildcard"));
    assert!(send("DELETE", "/files/a/b.txt", Some("Bearer secret")).ends_with("wildcard"));

    let _ = child.kill();
    let _ = child.wait();
    let _ = fs::remove_file(exe_path);
}

#[test]
fn test_route_trie_asan_ubsan_and_benchmark() {
    // 256-route server comparing linear llir_route_match vs precompiled trie dispatch
    let mut routes_src = String::new();
    for i in 0..255 {
        routes_src.push_str(&format!(
            "(Route \"GET\" \"/api/v1/resource_{:03}\" (Set sink {}))\n",
            i, i
        ));
    }
    routes_src.push_str("(Route \"GET\" \"/api/v1/items/{id}\" (Set sink 999))\n");

    let prog_src = format!(
        "(Set sink 0)\n(Serve \"127.0.0.1\" 0\n{})\n(P \"ok\")\n",
        routes_src
    );
    let prog = parse(&prog_src).unwrap();
    let base_c = Compiler::emit_native_c(&prog).unwrap();

    let marker = "int main(int argc, char** argv) {\n";
    let pos = base_c.find(marker).expect("Expected main");

    let mut linear_fn = String::from(
        r#"
static volatile int g_bench_sink = 0;
static void llir_linear_bench_dispatch(LlirHttpRequest* llir_curr_req) {
    int llir_handled = 0;
"#,
    );
    for i in 0..255 {
        linear_fn.push_str(&format!(
            "    if (!llir_handled && llir_route_match(llir_curr_req, \"GET\", \"/api/v1/resource_{:03}\")) {{ llir_handled = 1; g_bench_sink += {}; }}\n",
            i, i
        ));
    }
    linear_fn.push_str(
        r#"    if (!llir_handled && llir_route_match(llir_curr_req, "GET", "/api/v1/items/{id}")) { llir_handled = 1; g_bench_sink += 999; }
}
static double llir_now_ms(void) {
    struct timespec ts;
    timespec_get(&ts, TIME_UTC);
    return (double)ts.tv_sec * 1000.0 + (double)ts.tv_nsec / 1000000.0;
}
static void llir_run_route_bench(void) {
    LlirHttpRequest reqs[4];
    const char* paths[4] = {"/api/v1/resource_000", "/api/v1/resource_127", "/api/v1/resource_254", "/api/v1/items/abc"};
    for (int i = 0; i < 4; i++) {
        reqs[i].method = "GET";
        reqs[i].path = paths[i];
        reqs[i].body = "";
        reqs[i].body_len = 0;
        reqs[i].valid = 1;
    }
    const int ITERS = 100000;
    for (int run = 0; run < 5; run++) {
        double t0 = llir_now_ms();
        for (int k = 0; k < ITERS; k++) {
            llir_linear_bench_dispatch(&reqs[k & 3]);
        }
        double t1 = llir_now_ms();
        g_llir_tls_ev_req = &reqs[0];
        double t2 = llir_now_ms();
        for (int k = 0; k < ITERS; k++) {
            g_llir_tls_ev_req = &reqs[k & 3];
            llir_serve_worker_1(-1);
        }
        double t3 = llir_now_ms();
        g_llir_tls_ev_req = NULL;
        printf("RUN %d: linear=%.2f ms, trie=%.2f ms, speedup=%.2fx\n",
               run + 1, t1 - t0, t3 - t2, (t1 - t0) / ((t3 - t2) > 0.01 ? (t3 - t2) : 0.01));
    }
    printf("sink=%d\n", llir_v_sink);
    llir_cleanup();
}
"#,
    );

    let mut c_code = base_c.clone();
    c_code.insert_str(pos, &linear_fn);
    let main_pos = c_code.find(marker).unwrap() + marker.len();
    c_code.insert_str(main_pos, "    llir_run_route_bench();\n    return 0;\n");

    // 1. Strict -Werror ASan+UBSan correctness check
    let c_asan = Path::new("target_route_bench/test_route_asan.c");
    let exe_asan = Path::new(if cfg!(windows) {
        "target_route_bench/test_route_asan.exe"
    } else {
        "target_route_bench/test_route_asan"
    });
    build_c_asan(c_asan, exe_asan, &c_code, "-O1", true);
    let asan_run = Command::new(exe_asan)
        .output()
        .expect("run asan route bench");
    let _ = fs::remove_file(c_asan);
    let _ = fs::remove_file(exe_asan);
    assert!(
        asan_run.status.success(),
        "ASan route bench failed: {}",
        String::from_utf8_lossy(&asan_run.stderr)
    );

    // 2. Release -O2 benchmark (5 repeated runs x 100,000 requests over 256 routes)
    let c_o2 = Path::new("target_route_bench/test_route_o2.c");
    let exe_o2 = Path::new(if cfg!(windows) {
        "target_route_bench/test_route_o2.exe"
    } else {
        "target_route_bench/test_route_o2"
    });
    build_c_asan(c_o2, exe_o2, &c_code, "-O2", false);
    let o2_run = Command::new(exe_o2).output().expect("run O2 route bench");
    let _ = fs::remove_file(c_o2);
    let _ = fs::remove_file(exe_o2);
    assert!(
        o2_run.status.success(),
        "O2 route bench failed: {}",
        String::from_utf8_lossy(&o2_run.stderr)
    );
    let stdout = String::from_utf8_lossy(&o2_run.stdout);
    println!("{}", stdout);
    assert!(
        stdout.contains("RUN 5:"),
        "Expected 5 benchmark runs, got:\n{}",
        stdout
    );
}
