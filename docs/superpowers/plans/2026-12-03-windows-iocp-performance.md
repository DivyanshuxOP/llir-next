# Windows IOCP Performance Plan

> **For agentic workers:** Use `superpowers:executing-plans` to carry out this plan task by task. Keep changes local; do not commit or push.

**Goal:** Improve LLIR Windows HTTP throughput and tail latency without removing runtime behavior, using repeatable comparisons and profiler evidence.

**Architecture:** Keep the five-round, response-validating Windows harness as the common measurement path. Add a representative asynchronous Rust comparison, profile LLIR IOCP under matched workloads, and make one measured runtime change at a time. Accept a change only when the full correctness and performance gates pass.

**Tech Stack:** C11 runtime, Rust, Go, Node.js, Python benchmark client, Windows ETW/WPR, Cargo.

**Spec:** `docs/performance/llir-performance-research-2026-12-03.md`; latest five-round data: `target_v1_stress/iocp_paired_results.json` and `target_v1_stress/iocp_paired_summary.json`.

## Global Constraints

- Keep all LLIR features and routes; optimize implementation without deleting behavior.
- `crates/llirc/src/rt/*.c` plus `rt_prelude.h` remain the C runtime source of truth; keep `runtime_fwd.h` declarations synchronized.
- Every C change must pass `-std=c11 -Wall -Wextra -Werror` and ASan+UBSan.
- Run `cargo test --workspace` on Windows and `cd ~/llir && cargo test --workspace` for Linux parity after runtime changes.
- Do not commit, push, publish, or include personal server scripts or secrets.

## Review Focus

- HTTP keep-alive reaching LLIR's response-64 close boundary: clients reconnect and still receive complete responses.
- High concurrency under two-core affinity: no worker starvation or unbounded queue growth.
- `/echo` with a 4 KiB body: exact bytes and content length remain correct.
- Request IDs and JSON bodies: match the reference fixtures on every measured exchange.
- Shutdown during active or partial requests: pending IOCP operations complete or cancel safely.

---

### Task 1: Add an asynchronous Rust comparison fixture

**Files:**
- Create: `target_v1_stress/rust_async/Cargo.toml`
- Create: `target_v1_stress/rust_async/src/main.rs`
- Modify: `target_v1_stress/run_iocp_paired.py`

**Interfaces:**
- The fixture accepts the same database placeholder and port arguments as the existing fixtures.
- It serves `GET /bench`, `GET /json`, and `POST /echo`, returns `X-Request-Id`, honors keep-alive, and uses the same 63-request connection limit.
- Keep the current custom 16-worker Rust fixture as a separately named comparator.

- [ ] **Step 1: Add fixture checks** for status 200, request-ID echo, exact `/bench` body, semantic JSON equality, exact 4 KiB echo body, and connection close after request 63.
- [ ] **Step 2: Implement the fixture** with Tokio and Hyper HTTP/1, pinned to the same two server CPUs and using the same route payloads as LLIR, Go, and Node.
- [ ] **Step 3: Add the async Rust fixture to the paired harness** as a distinct server label; preserve separate rows for the custom Rust worker-pool fixture.
- [ ] **Step 4: Build and smoke-test both Rust fixtures** in release mode; require zero response mismatches.

### Task 2: Capture matched Windows CPU profiles

**Files:**
- Create: `target_v1_stress/profile_iocp.ps1`
- Read: `target_v1_stress/iocp_paired_results.json`
- Read: `target_v1_stress/iocp_paired_summary.json`

**Interfaces:**
- Profile LLIR IOCP on, LLIR IOCP off, Go, and async Rust using the existing two-core server affinity and the same validated routes.
- Save ETW traces and a small metadata JSON under ignored `target_v1_stress/` paths.

- [ ] **Step 1: Record environment metadata**: CPU model, process affinity, runtime versions, route, round duration, and `TIME_WAIT` before/after.
- [ ] **Step 2: Capture CPU samples** with Windows Performance Recorder for `/bench`, `/json`, and `/echo`; use a short warmup and a fixed measured window.
- [ ] **Step 3: Check profile validity**: each capture must have zero request errors, all response checks passing, and no competing benchmark process.
- [ ] **Step 4: Attribute LLIR CPU samples** to IOCP completion handling, HTTP parsing, route dispatch, response construction/copy, and queue/worker handoff where symbols permit.

### Task 3: Select one evidence-backed hotspot

**Files:**
- Review: `crates/llirc/src/rt/rt_net_sql.c`
- Review: `crates/llirc/src/codegen.rs`
- Modify only the file that owns the profiled hotspot.

- [ ] **Step 1: Write a short hypothesis** naming the hot function, the profile evidence, expected benefit, and the behavior that must not change.
- [ ] **Step 2: Add or update a focused regression** in `crates/llirc/tests/ev_fast_path_tests.rs` or `crates/llirc/tests/security_audit_tests.rs` before changing the runtime.
- [ ] **Step 3: Implement one narrow optimization** in the measured hot path; do not combine unrelated allocator, parser, and scheduler changes.
- [ ] **Step 4: Re-run the focused regression** on Windows and strict C11 ASan+UBSan compilation before the comparison suite.

### Task 4: Re-run the performance gate

**Files:**
- Modify: `target_v1_stress/run_iocp_paired.py` only if the fixture interface requires it.
- Output: ignored raw results and summaries under `target_v1_stress/`.

- [ ] **Step 1: Run five paired rounds** across LLIR IOCP on/off, Go, Node, custom Rust, and async Rust for all three keep-alive routes.
- [ ] **Step 2: Require zero errors** and exact body/request-ID validation for every measured response; capture per-sample `TIME_WAIT`, p50/p95/p99, throughput, server CPU, and peak RSS.
- [ ] **Step 3: Compare medians** against the saved baseline with the same CPU masks and client implementation.
- [ ] **Step 4: Keep the runtime change only if** correctness stays intact, target-route median throughput improves by at least 10%, no other route's median throughput regresses by more than 5%, no other route's median p99 regresses by more than 10%, and peak RSS does not rise by more than 5%; otherwise revert that change locally.

### Task 5: Verify the release candidate

**Files:**
- Verify: all runtime and header changes from Task 3.
- Update only if results change: `docs/performance/` report with command lines, fixture identities, sample counts, errors, medians, and limitations.

- [ ] **Step 1: Run** `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` on Windows.
- [ ] **Step 2: Run** `cargo test --workspace --quiet -- --test-threads=4` on Windows.
- [ ] **Step 3: Run Linux parity** with `cd ~/llir && cargo test --workspace`.
- [ ] **Step 4: Confirm** strict C11 warnings-as-errors and ASan+UBSan pass for affected emitted-C paths; confirm `git status` contains only intended local changes and leave all work uncommitted.
