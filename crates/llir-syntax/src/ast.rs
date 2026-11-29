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
    Serve,
    ServeTLS,
    Route,
    Param,
    ReqQuery,
    ReqHeader,

    // HTTP & Webhooks
    Http,
    HttpStatus,

    // Storage & KV & SQL
    KVSet,
    KVGet,
    SQL,
    SQLExec,
    SQLId,

    // JSON
    JGet,
    JPath,
    JDec,
    JEnc,

    // Dynamic Strings & Conversions
    Cat,
    Len,
    EqS,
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
    Trim,
    Lower,
    Upper,
    Rep,
    UrlEnc,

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
    Mkdir,
    DirList,

    // Crypto & WebSockets
    SHA256,
    HMAC,
    WSConnect,
    WSSend,
    WSRecv,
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

    // Functions
    Fn,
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
