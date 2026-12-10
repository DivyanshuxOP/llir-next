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
    let entry = entry.unwrap_or_else(|| PathBuf::from("src/main.llir"));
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

fn fnv1a_update(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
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
        } else if p.extension().and_then(|s| s.to_str()) == Some("llir") {
            out.push(p);
        }
    }
    Ok(())
}

fn compute_dep_record(base_dir: &Path, dep: &ManifestDep) -> Result<(String, String), String> {
    if let Some(ref rel) = dep.path {
        let resolved = if rel.is_absolute() {
            rel.clone()
        } else {
            base_dir.join(rel)
        };
        if !resolved.is_dir() {
            return Err(format!(
                "Dependency '{}' path does not exist or is not a directory: {}",
                dep.name,
                resolved.display()
            ));
        }
        let mut h: u64 = 0xcbf29ce484222325;
        let dep_manifest = resolved.join("llir.toml");
        if dep_manifest.is_file() {
            let data = fs::read(&dep_manifest)
                .map_err(|e| format!("Failed reading {}: {}", dep_manifest.display(), e))?;
            h = fnv1a_update(h, b"llir.toml\0");
            h = fnv1a_update(h, &data);
        }
        let mut files = Vec::new();
        collect_llir_files(&resolved, &mut files)?;
        files.sort();
        for f in files {
            let rel_f = f.strip_prefix(&resolved).unwrap_or(&f);
            let norm = rel_f.to_string_lossy().replace('\\', "/");
            let data =
                fs::read(&f).map_err(|e| format!("Failed reading {}: {}", f.display(), e))?;
            h = fnv1a_update(h, norm.as_bytes());
            h = fnv1a_update(h, b"\0");
            h = fnv1a_update(h, &data);
        }
        let src = format!("path:{}", rel.to_string_lossy().replace('\\', "/"));
        return Ok((src, format!("fnv1a64:{h:016x}")));
    }
    let git = dep.git.as_deref().unwrap_or("");
    let rev = dep.rev.as_deref().unwrap_or("");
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
