//! Embedded runtime inputs shared by standalone C output and the runtime cache.
//!
//! Keep the module order stable: it controls both standalone source emission and
//! cached object/archive construction.

use super::{Capabilities, TargetProfile};

pub(super) const RUNTIME_FWD_H: &str = include_str!("../runtime_fwd.h");
pub(super) const RT_PRELUDE_H: &str = include_str!("../rt/rt_prelude.h");

pub(super) const RUNTIME_MODULES: [(&str, &str); 15] = [
    ("core", include_str!("../rt/rt_core.c")),
    ("threads", include_str!("../rt/rt_threads.c")),
    ("ffi", include_str!("../rt/rt_ffi.c")),
    ("base64", include_str!("../rt/rt_base64.c")),
    ("fs", include_str!("../rt/rt_fs.c")),
    ("json", include_str!("../rt/rt_json.c")),
    ("net_sql", include_str!("../rt/rt_net_sql.c")),
    ("http_client", include_str!("../rt/rt_http_client.c")),
    ("process", include_str!("../rt/rt_process.c")),
    ("sqlite", include_str!("../rt/rt_sqlite.c")),
    ("ws", include_str!("../rt/rt_ws.c")),
    ("gpu", include_str!("../rt/rt_gpu.c")),
    ("regex_csv", include_str!("../rt/rt_regex_csv.c")),
    ("ui", include_str!("../rt/rt_ui.c")),
    ("ui_sdl3", include_str!("../rt/rt_ui_sdl3.c")),
];

pub(super) fn select_runtime_modules(
    target: TargetProfile,
    caps: &Capabilities,
) -> Vec<(&'static str, &'static str)> {
    match target {
        TargetProfile::Host => RUNTIME_MODULES
            .iter()
            .copied()
            .filter(|(name, _)| match *name {
                "core" | "threads" | "base64" | "json" | "regex_csv" | "ui" => true,
                "fs" => caps.fs || caps.net || caps.sqlite,
                "net_sql" | "http_client" | "ws" => caps.net || caps.sqlite,
                "sqlite" => caps.sqlite || caps.net,
                "process" => caps.sh || caps.net || caps.sqlite,
                "ffi" | "ui_sdl3" => caps.ffi,
                "gpu" => caps.gpu,
                _ => false,
            })
            .collect(),
        TargetProfile::Android => RUNTIME_MODULES
            .iter()
            .copied()
            .filter(|(name, _)| match *name {
                "core" | "threads" | "base64" | "json" => true,
                "fs" => caps.fs,
                "net_sql" | "http_client" | "ws" => caps.net,
                "sqlite" => caps.sqlite,
                "ffi" => caps.ffi,
                "process" | "gpu" | "regex_csv" | "ui" | "ui_sdl3" => false,
                _ => false,
            })
            .collect(),
    }
}

#[test]
fn runtime_headers_and_modules_stay_in_sync() {
    let includes: Vec<_> = include_str!("../runtime_stdlib.h")
        .lines()
        .filter(|line| line.starts_with("#include"))
        .collect();
    let mut expected = vec![r#"#include "rt/rt_prelude.h""#.to_owned()];
    for (name, source) in RUNTIME_MODULES {
        expected.push(format!(r#"#include "rt/rt_{name}.c""#));
        assert_eq!(
            source.lines().next(),
            Some(r#"#include "rt_prelude.h""#),
            "{name}"
        );
    }
    assert_eq!(includes, expected);
    let public: std::collections::HashSet<_> = RUNTIME_FWD_H.lines().collect();
    for declaration in RT_PRELUDE_H
        .lines()
        .filter(|line| line.starts_with("extern "))
    {
        assert!(
            !public.contains(declaration),
            "duplicate runtime declaration: {declaration}"
        );
    }
    for path in ["runtime_fwd.h", "../runtime_fwd.h"] {
        assert_eq!(
            RT_PRELUDE_H
                .matches(&format!("#include \"{path}\""))
                .count(),
            1
        );
    }
}
