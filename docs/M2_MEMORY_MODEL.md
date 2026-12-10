# M2.2 Memory & Ownership Model

**Status:** M2.2 specification and runtime contract  
**Parent decision record:** [M0 Architecture & Safety Decision Record](M0_DECISION_RECORD.md)

## 1. Hybrid Memory Tiers

LLIR combines five complementary mechanisms based on value lifetime:

| Mechanism | Cost | Purpose | Rules |
|---|---|---|---|
| **Stack / Value** (`Int`, `Flt`) | Zero heap cost | Numbers, booleans, loop counters | Passed and returned by value. |
| **Scoped Arenas** (`LlirScratch`, `LlirReqArena`) | Bump-pointer alloc, bulk free | Temporaries, HTTP request/loop bodies | Reset at loop/request boundaries (`llir_scratch_reset`, `llir_req_arena_leave`). |
| **Automatic Promotion** | Copy on escape | Returning/storing arena values (`Result`, `Struct`, `Map`, `Vec`, `Str`) into outer/global scope | `llir_val_promote_global_checked` deep-copies arena-owned data (max nesting depth `64`) before the inner arena is reclaimed. |
| **Explicit `Shared` & `Weak` RC** | Atomic refcount on control block | Long-lived or cross-thread shared objects without GC pauses | `(Shared val)` promotes `val` to an independent heap payload (`strong = 1`, `weak = 1`). `(Weak h)` takes a non-owning reference (`weak++`). `(Upgrade w)` returns `Result` (`Ok` or `Fail`). |
| **Deterministic Cleanup** | Immediate `free` on `strong == 0` | Preventing leaks and breaking cycles | `(Drop h)` decrements `strong` (freeing the payload when `strong == 0`) or `weak` (freeing the control block when `strong == 0 && weak == 0`). |

## 2. Lifetime, Aliasing, and Cycle Rules

1. **Arena Isolation:** Values allocated inside a request or loop arena (`g_llir_req_arena`) must never outlive `llir_req_arena_leave()` without promotion (`llir_result_leave_loop_arena`, `llir_val_promote_global_checked`, or wrapping in `Shared`).
2. **Thread Safety:**
   - Promoted globals (`Struct`, `Map`) freeze before concurrent `Thread` / `Serve` workers start.
   - `Shared` / `Weak` control blocks use C11 `<stdatomic.h>` (`atomic_int` strong/weak counts with CAS upgrade) so handles can be cloned (`Share`), upgraded (`Upgrade`), and dropped (`Drop`) across threads safely.
3. **Cycle Prevention:**
   - Strong `Shared` cycles are avoided by holding **`Weak`** handles for back-references or parent links.
   - Because `Weak` does not increment `strong`, dropping the owning `Shared` handle releases the payload immediately when `strong == 0`, even if `Weak` handles still exist.
4. **Immutable Sharing Default:**
   - `Shared` exposes read access via `(SharedGet h)` (`Dyn`); mutation happens either on interior synchronized/DB structures or by replacing a handle, avoiding data races on shared payloads.
