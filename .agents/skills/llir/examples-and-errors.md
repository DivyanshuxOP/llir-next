# Paired Examples and Common Errors

Every compact `.llir` example below has an equivalent readable `.llh` example. Both parse into the same AST, enforce the same `--cap` gates, and emit C11.

## 1. Typed Function, `while`, and Print (`--cap=none`)

```llir
(Fn add ((a Int) (b Int)) -> Int (Ret (+ a b)))
(Set value (Call add 2 3))
(While (< value 5) (Set value (+ value 1)))
(P (Cat "sum=" (Str value)))
```

```llh
fn add(a: Int, b: Int) -> Int {
    return a + b;
}
let value = add(2, 3);
while (value < 5) {
    value = value + 1;
}
@P(@Cat("sum=", @Str(value)));
```

## 2. `for` Loop and Conditional (`--cap=none`)

```llir
(Set total 0)
(For i 0 5 (If (== (% i 2) 0) (Set total (+ total i))))
(P (Cat "even_sum=" (Str total)))
```

```llh
let total = 0;
for i in 0..5 {
    if (i % 2 == 0) {
        total = total + i;
    }
}
@P(@Cat("even_sum=", @Str(total)));
```

## 3. Explicit `Result` Handling (`--cap=none`)

```llir
(Fn parse_pos ((x Int)) -> Result
    (If (<= x 0) (Ret (Fail "must be positive")))
    (Ret (Ok x)))
(Set res (Call parse_pos 7))
(If (IsOk res)
    (P (Cat "ok=" (Str (ResultValue res))))
    (P (Cat "err=" (ResultError res))))
```

```llh
fn parse_pos(x: Int) -> Result {
    if (x <= 0) {
        return @Fail("must be positive");
    }
    return @Ok(x);
}
let res = parse_pos(7);
if (@IsOk(res)) {
    @P(@Cat("ok=", @Str(@ResultValue(res))));
} else {
    @P(@Cat("err=", @ResultError(res)));
}
```

## 4. `StrBuf` Builder (`--cap=none`)

Use `SBNew`/`SBPush`/`SBStr`/`SBLen`/`SBFree` (do **not** invent `(StrBuf)`). Copy text with `SBStr` before calling `SBFree`.

```llir
(Set sb (SBNew))
(SBPush sb "hello ")
(SBPush sb "llir")
(Set out (SBStr sb))
(Set n (SBLen sb))
(SBFree sb)
(P (Cat out (Cat ":" (Str n))))
```

```llh
let sb = @SBNew();
@SBPush(sb, "hello ");
@SBPush(sb, "llir");
let out = @SBStr(sb);
let n = @SBLen(sb);
@SBFree(sb);
@P(@Cat(out, @Cat(":", @Str(n))));
```

## 5. Channel & Mutex (`--cap=none`)

Use `ChanNew`/`ChanSend`/`ChanRecv`/`ChanClose`/`ChanDrop` and `MutexNew`/`MutexLock`/`MutexUnlock`/`MutexDrop` (do **not** invent `(Channel)` or `(Mutex)`). `ChanSend` and `ChanRecv` return `Result` values — handle them explicitly.

```llir
(Set ch (ChanNew 4))
(Set sent (ChanSend ch "ping"))
(Set msg (ChanRecv ch))
(ChanClose ch)
(ChanDrop ch)
(Set m (MutexNew))
(MutexLock m)
(MutexUnlock m)
(MutexDrop m)
(If (And (IsOk sent) (IsOk msg)) (P (ResultValue msg)) (P (ResultError msg)))
```

```llh
let ch = @ChanNew(4);
let sent = @ChanSend(ch, "ping");
let msg = @ChanRecv(ch);
@ChanClose(ch);
@ChanDrop(ch);
let m = @MutexNew();
@MutexLock(m);
@MutexUnlock(m);
@MutexDrop(m);
if (@IsOk(sent) && @IsOk(msg)) {
    @P(@ResultValue(msg));
} else {
    @P(@ResultError(msg));
}
```

## 6. SQLite Parameterized Query (`--cap=sqlite`)

```llir
(Set db "app.db")
(SQLExec db "CREATE TABLE IF NOT EXISTS notes(id INTEGER PRIMARY KEY, body TEXT)")
(SQLExec db "INSERT INTO notes(body) VALUES(?)" "hi")
(P (SQL db "SELECT body FROM notes WHERE id = ?" (SQLId db)))
```

```llh
let db = "app.db";
@SQLExec(db, "CREATE TABLE IF NOT EXISTS notes(id INTEGER PRIMARY KEY, body TEXT)");
@SQLExec(db, "INSERT INTO notes(body) VALUES(?)", "hi");
@P(@SQL(db, "SELECT body FROM notes WHERE id = ?", @SQLId(db)));
```

## 7. HTTP Server Route (`--cap=net`)

Use `RespHeader` (not `RespHdr`).

```llir
(Serve "127.0.0.1" 8089
    (Route "GET" "/health"
        (RespHeader "Cache-Control" "no-store")
        (Resp 200 "application/json" "{\"ok\":1}")))
```

```llh
@Serve("127.0.0.1", 8089, @Route("GET", "/health", @RespHeader("Cache-Control", "no-store"), @Resp(200, "application/json", "{\"ok\":1}")));
```

## 8. Filesystem and Child Processes (`--cap=fs,sh`)

- Use `FW`/`FR`/`FA`/`FE` (not `WF`/`RF`).
- `Sh` returns captured standard output on Linux and combined standard output and error on Windows. Nothing is printed automatically. Prefer separate arguments for commands that take inputs. `Sh` invokes an executable directly, so a shell built-in is unavailable unless an equivalent executable is installed. The examples below require `cat` on `PATH`.

```llir
(FW "note.txt" "ready\n")
(ErrClr)
(Set output (Sh "cat" "note.txt"))
(If (> (Len (Err)) 0) (Ret 1))
(P output)
```

```llh
@FW("note.txt", "ready\n");
@ErrClr();
let output = @Sh("cat", "note.txt");
if (@Len(@Err()) > 0) {
    return 1;
}
@P(output);
```

## 9. Common Diagnostics & Fixes

- `E_SYNTAX` — Unsupported `module`/`llir`/`prog`: use real top-level forms such as `(Set x 1)` or `(Fn ...)`.
- `E_SYNTAX` — `Expected ':'`, `Expected '->'`, or `Expected ';'` in `.llh`: add param type annotations (`fn f(x: Int) -> Int`), return type, and statement semicolons.
- `E_SYNTAX` — `Expected '('` after `while` in `.llh`: write `while (i <= 10) { ... }`.
- `E_SYNTAX` — Unexpected `.` in `.llh`: LLIR has no dotted methods; use `@Op(...)` or imported functions.
- `E_RESULT` — Unused `Result`: bind with `Set`, return with `Ret`, or consume with `Try`, `IsOk`, `ResultValue`, `ResultError`, or `UnwrapOr`.
- `E_ARITY` — `P` takes **one** argument: use `(P (Cat "a=" (Str x)))`.
- `Malformed Map` / `Malformed Vec` — Use the literal forms `(M "k" "value")` and `(V 10 20)` or their `.llh` equivalents `{"k": "value"}` and `[10, 20]` when supplying entries. `Map` and `Vec` take a variable name and initialize it to an empty collection.
- `E_UNBOUND` — Invented opcode or missing import: check `SKILL.md` (all 221 opcodes) and `stdlib-reference.md` (all 459 functions / 40 modules), and call imported functions with `(Call name args...)` in `.llir`.
- `Reserved keyword cannot be used as identifier` — Rename variables such as `recv`, `send`, or `close` to descriptive names such as `recv_result` in either syntax.
- `E_CAPABILITY` — Pass the minimal explicit `--cap=<name>` (`net`, `sqlite`, `gpu`, `sh`, `fs`, `ffi`, `env`). Never auto-grant capabilities.
- Empty output from `Sh` — Check `Err` after clearing it before the call. Check whether the executable is installed in the target environment, including within the grading sandbox.
- `E_OWN_DOUBLE_FREE` / `E_OWN_USE_AFTER_FREE` / `E_OWN_LEAK` — Opt-in (`llirc inspect --ownership` / `LLIR_LSP_OWNERSHIP=1`): copy `SBStr` before `SBFree`, release each handle once, and drop/return acquired handles before leaving scope.
