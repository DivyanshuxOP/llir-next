//! Content-addressed runtime objects and static archives.
use super::caps::{fnv1a_64, fnv1a_64_update};
use super::runtime_sources::{RT_PRELUDE_H, RUNTIME_FWD_H, RUNTIME_MODULES};
use super::toolchain::find_archiver;
use super::{create_unique_temp_file, CodegenError};
use std::{fs, path::PathBuf, process::Command};

pub(super) fn ensure_cached_runtime_libs(
    compiler_cmd: &str,
) -> Result<(Vec<PathBuf>, bool), CodegenError> {
    let cache_dir = std::env::temp_dir().join("llir_rt_cache");
    let inc_hash = fnv1a_64_update(fnv1a_64(RUNTIME_FWD_H.as_bytes()), RT_PRELUDE_H.as_bytes());
    let mut obj_paths = Vec::with_capacity(RUNTIME_MODULES.len());
    let mut cache_hit = true;
    let platform_key: &[u8] = if cfg!(windows) { b"true" } else { b"false" };
    let inc_hash_hex = format!("{:016x}", inc_hash);
    let mut archive_hash = fnv1a_64(compiler_cmd.as_bytes());
    archive_hash = fnv1a_64_update(archive_hash, b":");
    archive_hash = fnv1a_64_update(archive_hash, platform_key);
    archive_hash = fnv1a_64_update(archive_hash, b":");
    archive_hash = fnv1a_64_update(archive_hash, inc_hash_hex.as_bytes());

    let base_hash = archive_hash;
    for (mod_name, mod_src) in &RUNTIME_MODULES {
        let mut hash = base_hash;
        hash = fnv1a_64_update(hash, b":");
        hash = fnv1a_64_update(hash, mod_src.as_bytes());
        archive_hash = fnv1a_64_update(archive_hash, b":");
        let module_hash_hex = format!("{:016x}", hash);
        archive_hash = fnv1a_64_update(archive_hash, module_hash_hex.as_bytes());
        let obj_path = cache_dir.join(format!("llir_mod_v2_{}_{:016x}.o", mod_name, hash));

        obj_paths.push(obj_path);
    }
    let lib_path = cache_dir.join(format!("libllir_rt_v2_{archive_hash:016x}.a"));
    if lib_path.is_file() {
        return Ok((vec![lib_path], true));
    }

    let include_dir = cache_dir.join(format!("include_v2_{inc_hash:016x}"));
    fs::create_dir_all(&include_dir)?;
    for (name, content) in [
        ("runtime_fwd.h", RUNTIME_FWD_H),
        ("rt_prelude.h", RT_PRELUDE_H),
    ] {
        let path = include_dir.join(name);
        if !path.exists() {
            let (tmp, _guard) = create_unique_temp_file("h")?;
            fs::write(&tmp, content)?;
            if let Err(err) = fs::rename(&tmp, &path) {
                if !path.exists() {
                    return Err(CodegenError::IoError(err));
                }
            }
        }
    }

    for ((mod_name, mod_src), obj_path) in RUNTIME_MODULES.iter().zip(&obj_paths) {
        if !obj_path.exists() {
            cache_hit = false;
            let (temp_c, _c_guard) = create_unique_temp_file("c")?;
            let (temp_o, _o_guard) = create_unique_temp_file("o")?;
            fs::write(&temp_c, mod_src)?;

            let output = Command::new(compiler_cmd)
                .args([
                    "-std=c11",
                    "-O2",
                    "-ffunction-sections",
                    "-fdata-sections",
                    "-DLLIR_OS_RUNTIME=1",
                    "-DLLIR_RT_EXPORT=1",
                    "-DLLIR_RT_FLAT_INC=1",
                    "-I",
                ])
                .arg(&include_dir)
                .arg("-c")
                .arg(&temp_c)
                .arg("-o")
                .arg(&temp_o)
                .output()?;

            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                return Err(CodegenError::CompileError(format!(
                    "Failed to compile runtime module '{}': {}",
                    mod_name, stderr
                )));
            }

            if let Err(e) = fs::rename(&temp_o, obj_path) {
                if !obj_path.exists() && fs::copy(&temp_o, obj_path).is_err() {
                    return Err(CodegenError::IoError(e));
                }
            }
        }
    }

    if let Some(ar_cmd) = find_archiver() {
        if !lib_path.exists() {
            cache_hit = false;
            let (temp_a, _a_guard) = create_unique_temp_file("a")?;
            let _ = fs::remove_file(&temp_a);
            let mut ar = Command::new(ar_cmd);
            ar.arg("rcs").arg(&temp_a);
            for op in &obj_paths {
                ar.arg(op);
            }
            let out = ar.output()?;
            if out.status.success() && fs::rename(&temp_a, &lib_path).is_err() && !lib_path.exists()
            {
                let _ = fs::copy(&temp_a, &lib_path);
            }
        }
        if lib_path.exists() {
            return Ok((vec![lib_path], cache_hit));
        }
    }

    Ok((obj_paths, cache_hit))
}
