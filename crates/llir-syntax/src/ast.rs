#[derive(Debug, Clone, PartialEq)]
pub enum Opcode {
    // Sockets & Networking
    Socket,
    Bind,
    Listen,
    Accept,
    Write,
    Read,
    Close,
    ReadReq,
    ReqMethod,
    ReqPath,
    ReqBody,
    Resp,
    RespHeader,
    Serve,
    ServeTLS,
    Route,
    Param,
    ReqQuery,
    ReqHeader,
    ReqId,
    HttpHeader,
    RespFile,
    ArgCount,
    ArgGet,

    // HTTP & Webhooks
    Http,
    HttpStatus,
    HttpRespHeader,

    // Storage & KV & SQL
    KVSet,
    KVGet,
    SQL,
    SQLExec,
    SQLId,
    SQLTxBegin,
    SQLTxExec,
    SQLTxQuery,
    SQLTxCommit,
    SQLTxRollback,

    // JSON
    JGet,
    JPath,
    JDec,
    JEnc,

    // Dynamic Strings & Conversions
    Cat,
    Len,
    EqS,
    EqSCT,
    Has,
    Str,
    IntCast,
    FltCast,
    Round,
    SubStr,
    Idx,
    Split,
    Words,
    Join,
    Starts,
    Ends,
    ByteAt,
    Chr,
    SBNew,
    SBPush,
    SBStr,
    SBLen,
    SBFree,
    Trim,
    Lower,
    Upper,
    Rep,
    UrlEnc,
    UrlDec,

    // Dynamic Vectors & Maps
    VecNew,
    VecLit,
    Push,
    VGet,
    VSet,
    VLen,
    MapNew,
    MapLit,
    MSet,
    MGet,
    MDel,
    MHas,
    MKeys,
    Each,

    // File & Directory I/O
    FileWrite,
    FileRead,
    FileAppend,
    FileExists,
    FSumInts,
    Mkdir,
    DirList,

    // Crypto & WebSockets
    B64Enc,
    B64Dec,
    SHA256,
    HMAC,
    WSConnect,
    WSSend,
    WSRecv,
    WSPoll,
    WSEof,
    WSCloseCode,
    WSClose,

    // Regex & CSV
    RxMatch,
    RxFind,
    RxRep,
    CSVDec,
    CSVEnc,

    // GPU Acceleration (OpenCL / SIMD CPU Fallback)
    GPUInfo,
    GPUAvailable,
    GPUAdd,
    GPUMul,
    GPUDot,
    GPUMatMul,
    GPUKernel,

    // Native GUI & Widgets
    MsgBox,
    Win,
    UILabel,
    UIInput,
    UIText,
    UIButton,
    UICheck,
    UIList,
    UIGet,
    UISet,
    UIAdd,
    UIClear,
    UIEnable,
    UIChecked,

    // Concurrency & Flow
    Thread,
    Loop,
    While,
    For,
    Break,
    Continue,
    Import,
    If,
    Do,
    Sleep,
    Ret,

    // Structured errors
    Ok,
    Fail,
    Result,
    IsOk,
    ResultValue,
    ResultError,
    Try,
    UnwrapOr,

    // Hybrid RC & deterministic cleanup (M2.2)
    Shared,
    Share,
    Weak,
    Upgrade,
    SharedGet,
    Drop,

    // Sync, Channels & Structured Tasks (M3.2)
    MutexNew,
    MutexLock,
    MutexUnlock,
    MutexDrop,
    ChanNew,
    ChanSend,
    ChanRecv,
    ChanClose,
    ChanDrop,
    WaitTasks,

    // Native FFI (M3.3)
    FFIOpen,
    FFISym,
    FFICall0,
    FFICall1,
    FFICall2,
    FFIClose,

    // M4.1 SDL3 2D Graphics Prototype
    SdlOpen,
    SdlPollQuit,
    SdlClear,
    SdlRect,
    SdlPresent,
    SdlClose,
    SdlText,
    SdlSetVsync,
    SdlMouseX,
    SdlMouseY,
    SdlMouseDown,
    SdlWheel,
    SdlEdit,
    SdlKeyDown,

    // Typed records
    Struct,
    Enum,
    Variant,
    Match,
    New,
    Field,
    FieldSet,

    // Functions
    Fn,
    Export,
    Call,

    // Memory & Arrays
    Arr,
    Put,
    Get,

    // System, Shell, Time & Errors
    Exec,
    Sh,
    Env,
    Epoch,
    TParse,
    TFmt,
    UUID,
    Err,
    ErrClr,

    // Variables & State
    Set,

    // I/O & Output
    Print,

    // Arithmetic
    Add,
    Sub,
    Mul,
    Div,
    Mod,

    // Comparison & Logic
    Eq,
    Neq,
    Lt,
    Lte,
    Gt,
    Gte,
    And,
    Or,
    Not,

    // Primitives
    Syscall(u32),
    ConstI32(i32),
    ConstF64(f64),
    ConstStr(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Atom(Opcode),
    List(Vec<Expr>),
    Ident(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    pub exprs: Vec<Expr>,
}
