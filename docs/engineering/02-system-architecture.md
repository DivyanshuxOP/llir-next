# 2. System architecture and ownership

[Next release plan](../strategy/LLIR_NEXT.md) · [Language comparison](../strategy/COMPARISON.md) · [Open gates](../strategy/GATES.csv)

Use this chapter to determine which interfaces a change can affect. The [source architecture map](../ARCHITECTURE.md) gives additional file-level detail. Solid connections below describe existing paths. Sections marked proposed describe future boundaries.

## Build and execution paths

```mermaid
flowchart TD
  A[".llir or .llh"] --> S["Syntax, conversion and source spans"]
  S --> C["llirc CLI and compiler"]
  M["Manifest, lock and imports"] --> C
  S --> L["LSP editor requests"]
  C --> V["Type and capability checks"]
  V --> G["Analysis and C lowering"]
  G --> T["Thin C and forward declarations"]
  G --> F["Standalone C and selected runtime sources"]
  G --> J["Android C library and ABI header"]
  R["Embedded C runtime inputs"] --> F
  R --> K["Runtime object and archive cache"]
  T --> N["Native compiler and linker"]
  K --> N
  F --> N
  N --> H["Windows or Linux program"]
  J --> B["NDK, JNI and Android host"]
  H --> O["OS services and optional native dependencies"]
```

A successful check validates the compiler path that it actually runs. It cannot prove native linking, dynamic library loading or successful application startup. Exercise a compiled artifact and the installed archive independently.

### Ownership map

| Boundary | Current implementation | Contract to preserve |
|---|---|---|
| Text to syntax | [Syntax crate](../../crates/llir-syntax/src), [conversion protocol](../SOURCE_CONVERSION_PROTOCOL.md) | Preserve source positions and distinguish unsupported conversions from parse errors. Format twice and compare. |
| Project inputs | [Manifest](../../crates/llirc/src/manifest.rs), [CLI](../../crates/llirc/src/main.rs) | Resolve dependencies consistently, detect changed locked inputs, report failures before output replacement. |
| Semantics | [Compiler](../../crates/llirc/src/codegen.rs), [type checker](../../crates/llirc/src/codegen/typecheck.rs), [signatures](../../crates/llirc/src/codegen/signatures.rs) | Agree on argument count, type, required permission, return value and error location. |
| Lowering | [Expressions](../../crates/llirc/src/codegen/lower_expr.rs), [statements](../../crates/llirc/src/codegen/lower_stmt.rs), [extensions](../../crates/llirc/src/codegen/lower_ext.rs) | Preserve evaluation order, evaluate side effects once and emit compatible declarations for both C paths. |
| Runtime construction | [Source selection](../../crates/llirc/src/codegen/runtime_sources.rs), [archive cache](../../crates/llirc/src/codegen/runtime_cache.rs), [native driver](../../crates/llirc/src/codegen/native.rs) | Reuse only compatible artifacts. Standalone output must compile independently. Thin output needs the matching archive. |
| Editor | [LSP](../../crates/llirc/src/lsp.rs) | Work from unsaved text, respect document versions and keep diagnostics consistent with CLI output. |
| Product libraries | [Standard modules](../../std), [reference applications](../../examples) | Put reusable policy behind small APIs. Keep application-specific data, roles and credentials in the application. |
| Distribution | [Workflow](../../.github/workflows/ci.yml), [Windows installer](../../install.ps1), [Linux installer](../../install.sh) | Publish the tested pair together. Preserve the installed executable until the replacement validates. |

### Capability and dependency model

The current host selector always includes core, threads, base64, JSON, regex/CSV and UI source modules. A host network **or** SQLite selection pulls in a group spanning filesystem, networking, client, WebSocket, process and database code. FFI selects the FFI and SDL3 paths. GPU has its own switch. Android uses a separate selection.

Three independent tests are needed. First, attempt a restricted opcode without its capability and check the diagnostic. Second, compile standalone C under each selection and resolve all references. Third, inspect the final binary's linked dependencies on that OS and execute the selected feature. Source inclusion, opcode authorization and final binary dependencies are different observations. The cached archive also has its own construction path. Avoid inferring its contents from standalone output.

**Proposed refactoring order.** Generate a table of actual C symbol dependencies. Extract shared declarations and narrow helpers before removing any source from the host group. Compare strict builds, imports, startup, peak RSS and behavior for each capability combination. Keep the old grouping if the change adds unresolved symbols or no measurable benefit.

## Runtime and resource ownership

Read the [lifetime table](../security/B4_OWNERSHIP_LIFETIME_TABLE_2026-12-19.md) and [memory model](../M2_MEMORY_MODEL.md) with each change to these boundaries.

| Resource | Valid scope | Handoff and finalization rule |
|---|---|---|
| Borrowed input or scratch string | Producing call or arena interval | Copy or promote before a return, queued task or longer-lived collection can outlast the source. |
| Request body and response buffers | Request through final write or cancellation | One owner releases each allocation. Account for partial writes and disconnects. |
| Shared value or channel payload | Explicit retained lifetime | Define the transfer point on successful send and who owns a rejected send. Drain or release queued items at close. |
| Database connection and transaction | Owning connection and its transaction | On failure roll back and reset before reuse. End the borrow before closing the connection. |
| FFI or JNI handle | Valid generation and active borrow | Deny new work during shutdown, drain outstanding users, release once and invalidate stale references. |
| Window, GPU buffer or audio resource | Device or UI owner | Respect thread affinity and release dependencies before destroying their parent. Treat device loss as a terminal state for old resources. |

Never assume a pointer carries an allocation header. Prove ownership before inspecting metadata. Track logical live bytes, retained allocator capacity, operating-system RSS and file handles separately.

## Service architecture

```mermaid
sequenceDiagram
  participant U as Client
  participant P as TLS proxy
  participant S as LLIR server
  participant W as Worker
  participant D as SQLite
  U->>P: Request
  P->>S: Bounded request and trusted metadata
  S->>S: Parse, validate limits and select route
  alt Proven short nonblocking route
    S-->>P: Validated response
  else Blocking or uncertain work
    S->>W: Admit under a bounded queue
    W->>W: Authenticate, authorize and validate
    W->>D: Begin and apply operation
    D-->>W: Commit or error
    W-->>S: Result and ownership transfer
    S-->>P: Response or explicit failure
  end
  P-->>U: Final response
```

This is the target staging topology. Proxy configuration and operating approval require separate evidence. Enforcement applicable to a fast route must occur before its response too. Keep database work, uncertain loops and external calls off the event-loop fast path. The [analysis](../../crates/llirc/src/codegen/analysis.rs), [route trie](../../crates/llirc/src/codegen/route_trie.rs) and [server runtime](../../crates/llirc/src/rt/rt_net_sql.c) form a single behavior boundary for that decision.

**Write contract.** Associate each logical operation with an authenticated principal and a stable request key. Validate input before opening a short transaction. Store the operation's outcome with the mutation. Return success after commit. If the response is lost, a matching retry reads that outcome. Reject reuse of the key for different content. [HTTP semantics](https://www.rfc-editor.org/rfc/rfc9110.html#section-9.2.2) informs the retry decision. A database marker cannot establish exactly-once delivery to an external system. Use provider idempotency support or explicit reconciliation.

## Platform boundaries

- **Desktop.** Keep application state independent of native widgets. Use [SDL3 adapters](../../std/ui_sdl3.llir) for rendering and [UI helpers](../../std/ui.llir) for controls. Test Win32 separately. Redraw and resize must preserve focus, selection and uncommitted edits.
- **Android.** The [ABI v2 contract](../ANDROID_MODULE_ABI_V2.md) owns byte bounds, handle generations and lifecycle admission. The [host template](../../templates/android) owns platform callback delivery. Persist recoverable state outside a single Activity instance. Check installed ABI identity before making device claims.
- **Discord.** Route Gateway events through an application policy check before persistence or REST actions. Retain cursors and deduplication keys across restart. Keep credentials out of fixtures.
- **Compute.** Use the [GPU runtime](../../crates/llirc/src/rt/rt_gpu.c) for optional acceleration. Define CPU-equivalent results and precision tolerances before selecting a device path. Rendering throughput and compute throughput need separate benchmarks.
- **Developer tooling.** Keep cloud model calls and credentials in a separate requester. A disposable worker receives only the task inputs, bounded source and immutable toolchain. A trusted grader checks bounded result data outside that worker.

## Architecture review exit

For each changed arrow, name its inputs, owner, allowed callers, failure representation, resource limit and cleanup path. Record whether a failure can leave a durable effect. Provide one test on each side of that arrow. If the change requires a new native dependency, update the [dependency inventory](../LLIR_DEPENDENCY_INVENTORY.md), test omission and prove rollback before expanding support.

---

LLIR engineering handbook · [1](01-research-and-decisions.md) · **2** · [3](03-engineering-principles.md) · [4](04-implementation-roadmap.md) · [5](05-testing-handbook.md) · [6](06-performance-and-reliability.md) · [7](07-release-and-operations.md) · [Documentation index](../README.md)
