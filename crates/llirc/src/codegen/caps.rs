#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptLevel {
    FastCompile,
    Release,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capabilities {
    pub net: bool,
    pub sqlite: bool,
    pub gpu: bool,
    pub sh: bool,
    pub fs: bool,
    pub ffi: bool,
    pub env: bool,
    pub fs_root: Option<String>,
}

impl Default for Capabilities {
    fn default() -> Self {
        Self::all()
    }
}

impl Capabilities {
    pub fn all() -> Self {
        Self {
            net: true,
            sqlite: true,
            gpu: true,
            sh: true,
            fs: true,
            ffi: true,
            env: true,
            fs_root: None,
        }
    }

    pub fn none() -> Self {
        Self {
            net: false,
            sqlite: false,
            gpu: false,
            sh: false,
            fs: false,
            ffi: false,
            env: false,
            fs_root: None,
        }
    }

    pub fn parse(spec: &str) -> Result<Self, String> {
        let trimmed = spec.trim();
        if trimmed.eq_ignore_ascii_case("all") {
            return Ok(Self::all());
        }
        if trimmed.eq_ignore_ascii_case("none") || trimmed.is_empty() {
            return Ok(Self::none());
        }
        let mut caps = Self::none();
        for part in trimmed.split(',') {
            let p = part.trim().to_ascii_lowercase();
            if p.is_empty() {
                continue;
            }
            match p.as_str() {
                "net" => caps.net = true,
                "sqlite" => caps.sqlite = true,
                "gpu" => caps.gpu = true,
                "sh" => caps.sh = true,
                "fs" => caps.fs = true,
                "ffi" => caps.ffi = true,
                "env" => caps.env = true,
                "all" => caps = Self::all(),
                "none" => {}
                _ => {
                    return Err(format!(
                    "Unknown capability '{}' (expected net, sqlite, gpu, sh, fs, ffi, env, all, none)",
                    part.trim()
                ))
                }
            }
        }
        Ok(caps)
    }
}

pub(super) fn fnv1a_64_update(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    h
}

pub(super) fn fnv1a_64(bytes: &[u8]) -> u64 {
    fnv1a_64_update(14695981039346656037, bytes)
}

#[cfg(test)]
mod cache_hash_tests {
    use super::{fnv1a_64, fnv1a_64_update};

    #[test]
    fn incremental_runtime_cache_hashes_match_legacy_keys() {
        let headers = ["runtime-forward-header", "standalone-prelude"];
        let modules = ["core-runtime-bytes", "network-runtime-bytes", ""];

        let legacy_header_key = format!("{}{}", headers[0], headers[1]);
        let legacy_header_hash = fnv1a_64(legacy_header_key.as_bytes());
        let mut incremental_header_hash = fnv1a_64(headers[0].as_bytes());
        incremental_header_hash = fnv1a_64_update(incremental_header_hash, headers[1].as_bytes());
        assert_eq!(incremental_header_hash, legacy_header_hash);

        for compiler in ["cc", "clang.exe"] {
            for platform in [false, true] {
                let inc_hash_hex = format!("{:016x}", legacy_header_hash);
                let prefix = format!("{}:{}:{:016x}", compiler, platform, legacy_header_hash);
                let mut legacy_archive_key = prefix.clone();
                let mut incremental_archive_hash = fnv1a_64(prefix.as_bytes());

                for module in modules {
                    let legacy_module_key = format!(
                        "{}:{}:{:016x}:{}",
                        compiler, platform, legacy_header_hash, module
                    );
                    let legacy_module_hash = fnv1a_64(legacy_module_key.as_bytes());

                    let platform_key: &[u8] = if platform { b"true" } else { b"false" };
                    let mut incremental_module_hash = fnv1a_64(compiler.as_bytes());
                    incremental_module_hash = fnv1a_64_update(incremental_module_hash, b":");
                    incremental_module_hash =
                        fnv1a_64_update(incremental_module_hash, platform_key);
                    incremental_module_hash = fnv1a_64_update(incremental_module_hash, b":");
                    incremental_module_hash =
                        fnv1a_64_update(incremental_module_hash, inc_hash_hex.as_bytes());
                    incremental_module_hash = fnv1a_64_update(incremental_module_hash, b":");
                    incremental_module_hash =
                        fnv1a_64_update(incremental_module_hash, module.as_bytes());
                    assert_eq!(incremental_module_hash, legacy_module_hash);

                    let module_hash_hex = format!("{:016x}", legacy_module_hash);
                    legacy_archive_key.push_str(&format!(":{}", module_hash_hex));
                    incremental_archive_hash = fnv1a_64_update(incremental_archive_hash, b":");
                    incremental_archive_hash =
                        fnv1a_64_update(incremental_archive_hash, module_hash_hex.as_bytes());
                }
                assert_eq!(
                    incremental_archive_hash,
                    fnv1a_64(legacy_archive_key.as_bytes())
                );
            }
        }
    }
}
