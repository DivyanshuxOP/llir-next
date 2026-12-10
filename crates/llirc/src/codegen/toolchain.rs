//! Host tool discovery used by the native compiler driver.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static HAS_LLD: OnceLock<bool> = OnceLock::new();
static HAS_GOLD: OnceLock<bool> = OnceLock::new();
static ARCHIVER_CMD: OnceLock<Option<String>> = OnceLock::new();
static HAS_TCC: OnceLock<bool> = OnceLock::new();

fn find_in_path(names: &[&str]) -> Option<String> {
    if let Some(paths) = std::env::var_os("PATH") {
        let dirs: Vec<PathBuf> = std::env::split_paths(&paths).collect();
        for &name in names {
            for dir in &dirs {
                let path = dir.join(name);
                if path.is_file() {
                    return Some(path.to_string_lossy().into_owned());
                }
            }
        }
    }
    None
}

pub(super) fn find_archiver() -> Option<&'static str> {
    ARCHIVER_CMD
        .get_or_init(|| {
            if cfg!(windows) {
                find_in_path(&["llvm-ar.exe", "ar.exe"])
            } else {
                find_in_path(&["ar", "llvm-ar"])
            }
        })
        .as_deref()
}

pub(super) fn has_tcc() -> bool {
    *HAS_TCC.get_or_init(|| {
        if cfg!(windows) {
            find_in_path(&["tcc.exe"]).is_some()
        } else {
            find_in_path(&["tcc"]).is_some()
        }
    })
}

pub(super) fn has_fast_linker_lld() -> bool {
    *HAS_LLD.get_or_init(|| {
        if !cfg!(windows) {
            return false;
        }
        if let Some(paths) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&paths) {
                if dir.join("ld.lld.exe").is_file() || dir.join("ld.lld").is_file() {
                    return true;
                }
            }
        }
        false
    })
}

pub(super) fn has_fast_linker_gold() -> bool {
    *HAS_GOLD.get_or_init(|| {
        if cfg!(windows) {
            return false;
        }
        Path::new("/usr/bin/ld.gold").exists()
    })
}
