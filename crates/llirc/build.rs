fn main() {
    // Match Linux's default 8 MiB main-thread stack on Windows debug builds.
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "windows" {
        let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
        if target_env == "msvc" {
            println!("cargo:rustc-link-arg-bin=llirc=/STACK:8388608");
        } else if target_env == "gnu" {
            println!("cargo:rustc-link-arg-bin=llirc=-Wl,--stack,8388608");
        }
    }
}
