use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestDep {
    pub name: String,
    pub path: Option<PathBuf>,
    pub git: Option<String>,
    pub rev: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectManifest {
    pub name: String,
    pub version: String,
    pub entry: PathBuf,
    pub output: Option<PathBuf>,
    pub cap: Option<String>,
    pub fast: bool,
    pub dependencies: Vec<ManifestDep>,
}

fn unquote(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        Ok(trimmed[1..trimmed.len() - 1].to_string())
    } else {
        Err(format!("expected quoted string, got '{}'", trimmed))
    }
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_quotes = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_quotes => escaped = true,
            '"' => in_quotes = !in_quotes,
            '#' if !in_quotes => return line[..idx].trim(),
            _ => {}
        }
    }
    line.trim()
}

fn valid_dep_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn parse_dep_entry(name: &str, raw: &str, ctx: &str) -> Result<ManifestDep, String> {
    if !valid_dep_name(name) {
        return Err(format!("{ctx}: Invalid dependency name '{name}'"));
    }
    let val = raw.trim();
    if val.starts_with('"') {
        let p = unquote(val)?;
        if p.is_empty() {
            return Err(format!("{ctx}: Dependency '{name}' path cannot be empty"));
        }
        return Ok(ManifestDep {
            name: name.to_string(),
            path: Some(PathBuf::from(p)),
            git: None,
            rev: None,
        });
    }
    if val.starts_with('{') && val.ends_with('}') {
        let inner = val[1..val.len() - 1].trim();
        let mut path = None;
        let mut git = None;
        let mut rev = None;
        for part in inner.split(',') {
            let p = part.trim();
            if p.is_empty() {
                continue;
            }
            let Some((dk, dv)) = p.split_once('=') else {
                return Err(format!("{ctx}: Invalid dependency attribute '{p}'"));
            };
            match dk.trim() {
                "path" => path = Some(PathBuf::from(unquote(dv)?)),
                "git" => git = Some(unquote(dv)?),
                "rev" => rev = Some(unquote(dv)?),
                other => {
                    return Err(format!(
                        "{ctx}: Unknown dependency key '{other}' for '{name}'"
                    ));
                }
            }
        }
        if let Some(ref g) = git {
            if g.is_empty() {
                return Err(format!(
                    "{ctx}: Dependency '{name}' git URL cannot be empty"
                ));
            }
            if rev.as_deref().unwrap_or("").is_empty() {
                return Err(format!(
                    "{ctx}: Git dependency '{name}' must specify pinned 'rev'"
                ));
            }
        } else if path.is_none() {
            return Err(format!(
                "{ctx}: Dependency '{name}' must specify 'path' or pinned 'git' + 'rev'"
            ));
        }
        return Ok(ManifestDep {
            name: name.to_string(),
            path,
            git,
            rev,
        });
    }
    Err(format!(
        "{ctx}: Dependency '{name}' must be a quoted path or inline table"
    ))
}

pub fn load_manifest(path: &Path) -> Result<ProjectManifest, String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("Failed reading manifest {}: {}", path.display(), e))?;
    let raw = raw.trim_start_matches('\u{feff}');
    let mut name: Option<String> = None;
    let mut version = "0.1.0".to_string();
    let mut entry: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut cap: Option<String> = None;
    let mut fast = false;
    let mut dependencies = Vec::new();
    let mut section = String::new();

    for (idx, line) in raw.lines().enumerate() {
        let stripped = strip_toml_comment(line);
        if stripped.is_empty() {
            continue;
        }
        if stripped.starts_with('[') && stripped.ends_with(']') {
            section = stripped[1..stripped.len() - 1].trim().to_string();
            continue;
        }
        let Some((k, v)) = stripped.split_once('=') else {
            return Err(format!(
                "{}:{}: Invalid manifest line",
                path.display(),
                idx + 1
            ));
        };
        let key = k.trim();
        let val = v.trim();
        if section == "dependencies" {
            let loc = format!("{}:{}", path.display(), idx + 1);
            dependencies.push(parse_dep_entry(key, val, &loc)?);
            continue;
        }
        if !section.is_empty() {
            return Err(format!(
                "{}:{}: Unknown manifest section '[{}]'",
                path.display(),
                idx + 1,
                section
            ));
        }
        match key {
            "name" => name = Some(unquote(val)?),
            "version" => version = unquote(val)?,
            "entry" => entry = Some(PathBuf::from(unquote(val)?)),
            "output" => output = Some(PathBuf::from(unquote(val)?)),
            "cap" => cap = Some(unquote(val)?),
            "fast" => match val {
                "true" => fast = true,
                "false" => fast = false,
                _ => {
                    return Err(format!(
                        "{}:{}: 'fast' must be true or false",
                        path.display(),
                        idx + 1
                    ));
                }
            },
            other => {
                return Err(format!(
                    "{}:{}: Unknown manifest key '{}'",
                    path.display(),
                    idx + 1,
                    other
                ));
            }
        }
    }

    let name = name.ok_or_else(|| format!("{}: Missing required 'name'", path.display()))?;
    let entry = entry.unwrap_or_else(|| {
        let project_root = path.parent().unwrap_or_else(|| Path::new("."));
        if project_root.join("src/main.llh").exists()
            && !project_root.join("src/main.llir").exists()
        {
            PathBuf::from("src/main.llh")
        } else {
            PathBuf::from("src/main.llir")
        }
    });
    dependencies.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(ProjectManifest {
        name,
        version,
        entry,
        output,
        cap,
        fast,
        dependencies,
    })
}

struct Sha256 {
    state: [u32; 8],
    bit_len: u64,
    buf: [u8; 64],
    buf_len: usize,
}

impl Sha256 {
    fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            bit_len: 0,
            buf: [0u8; 64],
            buf_len: 0,
        }
    }

    fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
            0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
            0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
            0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
            0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
            0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
            0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
            0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
            0xc67178f2,
        ];
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (idx, val) in [a, b, c, d, e, f, g, h].into_iter().enumerate() {
            state[idx] = state[idx].wrapping_add(val);
        }
    }

    fn update(&mut self, data: &[u8]) {
        self.bit_len = self.bit_len.wrapping_add((data.len() as u64) * 8);
        let mut idx = 0;
        while idx < data.len() {
            let take = (64 - self.buf_len).min(data.len() - idx);
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[idx..idx + take]);
            self.buf_len += take;
            idx += take;
            if self.buf_len == 64 {
                let block = self.buf;
                Self::compress(&mut self.state, &block);
                self.buf_len = 0;
            }
        }
    }

    fn finish_hex(mut self) -> String {
        let bit_len = self.bit_len;
        self.update(&[0x80]);
        if self.buf_len > 56 {
            while self.buf_len < 64 {
                self.buf[self.buf_len] = 0;
                self.buf_len += 1;
            }
            let block = self.buf;
            Self::compress(&mut self.state, &block);
            self.buf_len = 0;
        }
        while self.buf_len < 56 {
            self.buf[self.buf_len] = 0;
            self.buf_len += 1;
        }
        self.buf[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.buf;
        Self::compress(&mut self.state, &block);
        self.state.iter().map(|w| format!("{w:08x}")).collect()
    }
}

fn collect_llir_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| {
        format!(
            "Failed reading dependency directory {}: {}",
            dir.display(),
            e
        )
    })?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let p = entry.path();
        if p.is_dir() {
            collect_llir_files(&p, out)?;
        } else if matches!(p.extension().and_then(|s| s.to_str()), Some("llir" | "llh")) {
            out.push(p);
        }
    }
    Ok(())
}

fn compute_dep_record(base_dir: &Path, dep: &ManifestDep) -> Result<(String, String), String> {
    if let Some(ref rel) = dep.path {
        if rel.is_absolute()
            || rel.components().any(|c| {
                matches!(
                    c,
                    std::path::Component::ParentDir | std::path::Component::Prefix(_)
                )
            })
        {
            return Err(format!(
                "Dependency '{}' path must be relative to the project root without '..': {}",
                dep.name,
                rel.display()
            ));
        }
        let effective_base = if base_dir.as_os_str().is_empty() {
            Path::new(".")
        } else {
            base_dir
        };
        let resolved = effective_base.join(rel);
        if !resolved.is_dir() {
            return Err(format!(
                "Dependency '{}' path does not exist or is not a directory: {}",
                dep.name,
                resolved.display()
            ));
        }
        let canon_base = fs::canonicalize(effective_base).map_err(|e| e.to_string())?;
        let canon_resolved = fs::canonicalize(&resolved).map_err(|e| e.to_string())?;
        if !canon_resolved.starts_with(&canon_base) {
            return Err(format!(
                "Dependency '{}' path escapes project root: {}",
                dep.name,
                rel.display()
            ));
        }
        let mut h = Sha256::new();
        let dep_manifest = resolved.join("llir.toml");
        if dep_manifest.is_file() {
            let data = fs::read(&dep_manifest)
                .map_err(|e| format!("Failed reading {}: {}", dep_manifest.display(), e))?;
            h.update(b"llir.toml\0");
            h.update(&data);
        }
        let mut files = Vec::new();
        collect_llir_files(&resolved, &mut files)?;
        files.sort();
        for f in files {
            let rel_f = f.strip_prefix(&resolved).unwrap_or(&f);
            let norm = rel_f.to_string_lossy().replace('\\', "/");
            let data =
                fs::read(&f).map_err(|e| format!("Failed reading {}: {}", f.display(), e))?;
            h.update(norm.as_bytes());
            h.update(b"\0");
            h.update(&data);
        }
        let src = format!("path:{}", rel.to_string_lossy().replace('\\', "/"));
        return Ok((src, format!("sha256:{}", h.finish_hex())));
    }
    let git = dep.git.as_deref().unwrap_or("");
    let rev = dep.rev.as_deref().unwrap_or("");
    if !((rev.len() == 40 || rev.len() == 64) && rev.bytes().all(|b| b.is_ascii_hexdigit())) {
        return Err(format!(
            "Git dependency '{}' rev must be an immutable 40- or 64-character hex commit SHA: '{}'",
            dep.name, rev
        ));
    }
    Ok((format!("git:{git}#{rev}"), format!("pinned:{rev}")))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LockedPackage {
    source: String,
    digest: String,
}

fn parse_lockfile(path: &Path) -> Result<BTreeMap<String, LockedPackage>, String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("Failed reading lockfile {}: {}", path.display(), e))?;
    let raw = raw.trim_start_matches('\u{feff}');
    let mut pkgs = BTreeMap::new();
    let mut cur_name: Option<String> = None;
    let mut cur_src: Option<String> = None;
    let mut cur_dig: Option<String> = None;
    let mut in_pkg = false;

    let flush = |pkgs: &mut BTreeMap<String, LockedPackage>,
                 name: &mut Option<String>,
                 src: &mut Option<String>,
                 dig: &mut Option<String>|
     -> Result<(), String> {
        if let Some(n) = name.take() {
            let s = src
                .take()
                .ok_or_else(|| format!("{}: Missing source for '{n}'", path.display()))?;
            let d = dig
                .take()
                .ok_or_else(|| format!("{}: Missing digest for '{n}'", path.display()))?;
            pkgs.insert(
                n,
                LockedPackage {
                    source: s,
                    digest: d,
                },
            );
        }
        Ok(())
    };

    for (idx, line) in raw.lines().enumerate() {
        let stripped = strip_toml_comment(line);
        if stripped.is_empty() {
            continue;
        }
        if stripped == "[[package]]" {
            flush(&mut pkgs, &mut cur_name, &mut cur_src, &mut cur_dig)?;
            in_pkg = true;
            continue;
        }
        let Some((k, v)) = stripped.split_once('=') else {
            return Err(format!(
                "{}:{}: Invalid lockfile line",
                path.display(),
                idx + 1
            ));
        };
        let key = k.trim();
        let val = v.trim();
        if !in_pkg {
            if key == "version" && val == "1" {
                continue;
            }
            return Err(format!(
                "{}:{}: Unsupported lockfile header '{}'",
                path.display(),
                idx + 1,
                key
            ));
        }
        match key {
            "name" => cur_name = Some(unquote(val)?),
            "source" => cur_src = Some(unquote(val)?),
            "digest" => cur_dig = Some(unquote(val)?),
            other => {
                return Err(format!(
                    "{}:{}: Unknown lockfile key '{other}'",
                    path.display(),
                    idx + 1
                ));
            }
        }
    }
    flush(&mut pkgs, &mut cur_name, &mut cur_src, &mut cur_dig)?;
    Ok(pkgs)
}

pub fn sync_or_verify_lockfile(
    manifest_path: &Path,
    manifest: &ProjectManifest,
    locked: bool,
) -> Result<(), String> {
    let base_dir = manifest_path.parent().unwrap_or_else(|| Path::new("."));
    let lock_path = base_dir.join("llir.lock");

    let mut expected = BTreeMap::new();
    for dep in &manifest.dependencies {
        let (source, digest) = compute_dep_record(base_dir, dep)?;
        expected.insert(dep.name.clone(), LockedPackage { source, digest });
    }

    if !lock_path.exists() {
        if expected.is_empty() {
            return Ok(());
        }
        if locked {
            return Err(format!(
                "Missing {} with --locked; run build/check without --locked to generate it",
                lock_path.display()
            ));
        }
        let mut out = String::from("# Auto-generated by llirc lockfile\nversion = 1\n");
        for (name, pkg) in &expected {
            out.push_str(&format!(
                "\n[[package]]\nname = \"{name}\"\nsource = \"{}\"\ndigest = \"{}\"\n",
                pkg.source, pkg.digest
            ));
        }
        fs::write(&lock_path, out)
            .map_err(|e| format!("Failed writing lockfile {}: {}", lock_path.display(), e))?;
        return Ok(());
    }

    let actual = parse_lockfile(&lock_path)?;
    if actual.len() != expected.len() {
        return Err(format!(
            "Lockfile {} is out of sync with llir.toml ({} locked vs {} declared)",
            lock_path.display(),
            actual.len(),
            expected.len()
        ));
    }
    for (name, exp) in &expected {
        let Some(act) = actual.get(name) else {
            return Err(format!(
                "Dependency '{name}' missing from {}",
                lock_path.display()
            ));
        };
        if act != exp {
            return Err(format!(
                "Lockfile mismatch for '{name}' in {}: expected {} ({}), found {} ({})",
                lock_path.display(),
                exp.source,
                exp.digest,
                act.source,
                act.digest
            ));
        }
    }
    Ok(())
}

/// Verify that every dependency locked in `llir.lock` is present in `cache_dir`
/// with a matching SHA-256 digest (for offline builds).
pub fn verify_offline_cache(manifest_path: &Path, cache_dir: &Path) -> Result<Vec<String>, String> {
    let base_dir = manifest_path.parent().unwrap_or_else(|| Path::new("."));
    let lock_path = base_dir.join("llir.lock");
    let locked = parse_lockfile(&lock_path)?;
    let mut missing = Vec::new();
    let mut verified = Vec::new();

    for (name, pkg) in &locked {
        let cached_dir = cache_dir.join(name);
        if !cached_dir.is_dir() {
            missing.push(format!("{name} ({})", pkg.digest));
            continue;
        }
        let synth = ManifestDep {
            name: name.clone(),
            path: Some(PathBuf::from(name)),
            git: None,
            rev: None,
        };
        let (_, actual_digest) = compute_dep_record(cache_dir, &synth)?;
        if pkg.digest.starts_with("sha256:") && actual_digest != pkg.digest {
            return Err(format!(
                "Offline cache digest mismatch for '{name}': expected {}, found {}",
                pkg.digest, actual_digest
            ));
        }
        verified.push(name.clone());
    }

    if !missing.is_empty() {
        return Err(format!(
            "Offline cache missing dependencies: {}",
            missing.join(", ")
        ));
    }
    Ok(verified)
}

#[cfg(test)]
mod pkg_tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp(prefix: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}_{}_{stamp}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn pkg03_offline_cache_empty_warm_and_partial() {
        let ws = tmp("llir_pkg03");
        let app = ws.join("app");
        let dep = app.join("vendor").join("util");
        let cache = ws.join("cache");
        fs::create_dir_all(&dep).unwrap();
        fs::create_dir_all(&cache).unwrap();
        fs::write(
            dep.join("lib.llir"),
            "(Fn add_one ((x Int)) -> Int (Ret (+ x 1)))\n",
        )
        .unwrap();
        let manifest_path = app.join("llir.toml");
        fs::write(
            &manifest_path,
            "name = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nutil = \"vendor/util\"\n",
        )
        .unwrap();

        let m = load_manifest(&manifest_path).unwrap();
        sync_or_verify_lockfile(&manifest_path, &m, false).unwrap();

        // Empty cache lists missing item
        let empty_err = verify_offline_cache(&manifest_path, &cache).unwrap_err();
        assert!(empty_err.contains("util"), "got: {empty_err}");

        // Warm cache verifies digest match
        let cached_util = cache.join("util");
        fs::create_dir_all(&cached_util).unwrap();
        fs::copy(dep.join("lib.llir"), cached_util.join("lib.llir")).unwrap();
        let ok = verify_offline_cache(&manifest_path, &cache).unwrap();
        assert_eq!(ok, vec!["util".to_string()]);

        // Partial/tampered artifact rejected
        fs::write(cached_util.join("lib.llir"), "(Fn add_one").unwrap();
        let bad_err = verify_offline_cache(&manifest_path, &cache).unwrap_err();
        assert!(bad_err.contains("digest mismatch"), "got: {bad_err}");

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn pkg05_workspace_shared_module_propagation_and_conflict() {
        let ws = tmp("llir_pkg05");
        let app_a = ws.join("app_a");
        let app_b = ws.join("app_b");
        for app in [&app_a, &app_b] {
            let shared = app.join("deps").join("shared");
            fs::create_dir_all(&shared).unwrap();
            fs::write(shared.join("mod.llir"), "(Fn ver () -> Int (Ret 1))\n").unwrap();
            fs::write(
                app.join("llir.toml"),
                "name = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nshared = \"deps/shared\"\n",
            )
            .unwrap();
        }

        let m_a = load_manifest(&app_a.join("llir.toml")).unwrap();
        let m_b = load_manifest(&app_b.join("llir.toml")).unwrap();
        sync_or_verify_lockfile(&app_a.join("llir.toml"), &m_a, false).unwrap();
        sync_or_verify_lockfile(&app_b.join("llir.toml"), &m_b, false).unwrap();

        let lock_a = parse_lockfile(&app_a.join("llir.lock")).unwrap();
        let lock_b = parse_lockfile(&app_b.join("llir.lock")).unwrap();
        assert_eq!(lock_a["shared"].digest, lock_b["shared"].digest);

        // Mutate shared dep in app_b -> --locked detects drift/conflict immediately
        fs::write(
            app_b.join("deps").join("shared").join("mod.llir"),
            "(Fn ver () -> Int (Ret 2))\n",
        )
        .unwrap();
        let drift = sync_or_verify_lockfile(&app_b.join("llir.toml"), &m_b, true).unwrap_err();
        assert!(drift.contains("Lockfile mismatch"), "got: {drift}");

        // Refresh app_b lockfile -> digests now intentionally differ from app_a
        fs::remove_file(app_b.join("llir.lock")).unwrap();
        sync_or_verify_lockfile(&app_b.join("llir.toml"), &m_b, false).unwrap();
        let lock_b2 = parse_lockfile(&app_b.join("llir.lock")).unwrap();
        assert_ne!(lock_a["shared"].digest, lock_b2["shared"].digest);

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn pkg07_consumer_upgrade_pin_and_rollback() {
        let ws = tmp("llir_pkg07");
        let consumer = ws.join("consumer");
        let dep = consumer.join("deps").join("lib");
        fs::create_dir_all(&dep).unwrap();
        let lib_file = dep.join("api.llir");
        let v1 = "(Fn greet () -> Str (Ret \"hello v1\"))\n";
        let v1_compat = "(Fn greet () -> Str (Ret \"hello v1\"))\n(Fn extra () -> Int (Ret 1))\n";
        let manifest_path = consumer.join("llir.toml");
        fs::write(
            &manifest_path,
            "name = \"consumer\"\nversion = \"1.0.0\"\n\n[dependencies]\nlib = \"deps/lib\"\n",
        )
        .unwrap();

        // 1. Pin v1
        fs::write(&lib_file, v1).unwrap();
        let m = load_manifest(&manifest_path).unwrap();
        sync_or_verify_lockfile(&manifest_path, &m, false).unwrap();
        let lock_v1 = fs::read_to_string(consumer.join("llir.lock")).unwrap();

        // 2. Upgrade to v1_compat -> --locked rejects unapproved change
        fs::write(&lib_file, v1_compat).unwrap();
        let err = sync_or_verify_lockfile(&manifest_path, &m, true).unwrap_err();
        assert!(err.contains("Lockfile mismatch"), "got: {err}");

        // 3. Approve upgrade by refreshing lockfile
        fs::remove_file(consumer.join("llir.lock")).unwrap();
        sync_or_verify_lockfile(&manifest_path, &m, false).unwrap();
        assert!(sync_or_verify_lockfile(&manifest_path, &m, true).is_ok());

        // 4. Reverse/rollback to v1 source + original v1 lockfile
        fs::write(&lib_file, v1).unwrap();
        fs::write(consumer.join("llir.lock"), &lock_v1).unwrap();
        assert!(sync_or_verify_lockfile(&manifest_path, &m, true).is_ok());

        let _ = fs::remove_dir_all(&ws);
    }
}
