//! Embedded runtime inputs shared by standalone C output and the runtime cache.
//!
//! Keep the module order stable: it controls both standalone source emission and
//! cached object/archive construction.

pub(super) const RUNTIME_FWD_H: &str = include_str!("../runtime_fwd.h");
pub(super) const RT_PRELUDE_H: &str = include_str!("../rt/rt_prelude.h");

pub(super) const RUNTIME_MODULES: [(&str, &str); 11] = [
    ("core", include_str!("../rt/rt_core.c")),
    ("threads", include_str!("../rt/rt_threads.c")),
    ("ffi", include_str!("../rt/rt_ffi.c")),
    ("base64", include_str!("../rt/rt_base64.c")),
    ("fs", include_str!("../rt/rt_fs.c")),
    ("json", include_str!("../rt/rt_json.c")),
    ("net_sql", include_str!("../rt/rt_net_sql.c")),
    ("gpu", include_str!("../rt/rt_gpu.c")),
    ("regex_csv", include_str!("../rt/rt_regex_csv.c")),
    ("ui", include_str!("../rt/rt_ui.c")),
    ("ui_sdl3", include_str!("../rt/rt_ui_sdl3.c")),
];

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
