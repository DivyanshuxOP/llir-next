import tiktoken

def run_benchmark():
    enc = tiktoken.get_encoding("o200k_base")
    
    python_code = """import socket, threading
def handle(c):
    while True:
        data = c.recv(1024)
        if not data: break
        c.sendall(data)
    c.close()

srv = socket.socket()
srv.bind(("0.0.0.0", 8888))
srv.listen(1)
while True:
    c, addr = srv.accept()
    threading.Thread(target=handle, args=(c,)).start()
"""

    rust_code = """use std::net::{TcpListener, TcpStream};
use std::thread;
use std::io::{Read, Write};

fn handle(mut stream: TcpStream) {
    let mut buf = [0; 1024];
    loop {
        let len = stream.read(&mut buf).unwrap_or(0);
        if len == 0 { break; }
        stream.write_all(&buf[..len]).unwrap();
    }
}

fn main() {
    let listener = TcpListener::bind("0.0.0.0:8888").unwrap();
    for stream in listener.incoming() {
        if let Ok(s) = stream {
            thread::spawn(move || handle(s));
        }
    }
}
"""

    llir_code = '(S)(B last "0.0.0.0" 8888)(L last)(Loop(A last c)(T(E c)))'

    py_tokens = len(enc.encode(python_code))
    rust_tokens = len(enc.encode(rust_code))
    llir_tokens = len(enc.encode(llir_code))

    print(f"Token counts under o200k_base:")
    print(f"  Python: {py_tokens} tokens")
    print(f"  Rust:   {rust_tokens} tokens")
    print(f"  LLIR:   {llir_tokens} tokens")
    print(f"  LLIR is {llir_tokens / py_tokens * 100:.1f}% of Python size")
    print(f"  LLIR is {llir_tokens / rust_tokens * 100:.1f}% of Rust size")

    assert llir_tokens < py_tokens * 0.4, f"LLIR tokens ({llir_tokens}) not < 40% of Python ({py_tokens})"

    print("Benchmark assertion PASSED!")

if __name__ == "__main__":
    run_benchmark()
