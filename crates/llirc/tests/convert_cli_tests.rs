use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("llirc-convert-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn run_llirc(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_llirc"))
            .args(args)
            .current_dir(&self.0)
            .output()
            .unwrap()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn cli_convert_roundtrip_force_guard_and_direct_llh_build_parity() {
    let tmp = TempDir::new("parity");
    let src_dir = tmp.0.join("src");
    let human_dir = tmp.0.join("human");
    fs::create_dir_all(&src_dir).unwrap();
    fs::create_dir_all(&human_dir).unwrap();

    fs::write(
        src_dir.join("helper.llir"),
        "(Fn square ((x Int)) -> Int (Ret (* x x)))\n",
    )
    .unwrap();

    let app_llir = r#"(Import "helper.llir")
(Set nums (V 2 3 4))
(Set total 0)
(Each n nums
    (Set total (+ total (Call square n)))
)
(P total)
"#;
    fs::write(src_dir.join("app.llir"), app_llir).unwrap();

    // 1. Convert .llir -> .llh in another directory (relocates relative import).
    let out = tmp.run_llirc(&[
        "convert",
        "src/app.llir",
        "--to",
        "human",
        "-o",
        "human/app.llh",
    ]);
    assert!(
        out.status.success(),
        "convert to human failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let llh_text = fs::read_to_string(human_dir.join("app.llh")).unwrap();
    assert!(llh_text.contains("import \"../src/helper.llir\";"));
    assert!(llh_text.contains("[2, 3, 4]"));

    // 2. Overwrite guard refuses without --force, succeeds with --force.
    let no_force = tmp.run_llirc(&[
        "convert",
        "src/app.llir",
        "--to",
        "human",
        "-o",
        "human/app.llh",
    ]);
    assert!(
        !no_force.status.success(),
        "expected overwrite refusal without --force"
    );
    let with_force = tmp.run_llirc(&[
        "convert",
        "src/app.llir",
        "--to",
        "human",
        "-o",
        "human/app.llh",
        "--force",
    ]);
    assert!(
        with_force.status.success(),
        "convert with --force failed: {}",
        String::from_utf8_lossy(&with_force.stderr)
    );

    // 3. Convert human/app.llh -> src/roundtrip.llir (relocates back to helper.llir).
    let to_compact = tmp.run_llirc(&[
        "convert",
        "human/app.llh",
        "--to",
        "compact",
        "-o",
        "src/roundtrip.llir",
    ]);
    assert!(
        to_compact.status.success(),
        "convert to compact failed: {}",
        String::from_utf8_lossy(&to_compact.stderr)
    );
    let roundtrip_text = fs::read_to_string(src_dir.join("roundtrip.llir")).unwrap();
    assert!(roundtrip_text.contains("(Import \"helper.llir\")"));

    // 4. Convert src/app.llir -> src/app.llh (same dir) for direct .llh build parity.
    let same_dir = tmp.run_llirc(&[
        "convert",
        "src/app.llir",
        "--to",
        "human",
        "-o",
        "src/app.llh",
    ]);
    assert!(
        same_dir.status.success(),
        "convert same-dir to human failed: {}",
        String::from_utf8_lossy(&same_dir.stderr)
    );

    // 5. Compile src/app.llir, src/app.llh, and src/roundtrip.llir and verify identical stdout.
    let bin_ext = if cfg!(windows) { ".exe" } else { "" };
    let exe_llir = tmp.0.join(format!("app_llir{bin_ext}"));
    let exe_llh = tmp.0.join(format!("app_llh{bin_ext}"));
    let exe_rt = tmp.0.join(format!("app_rt{bin_ext}"));

    let b1 = tmp.run_llirc(&["src/app.llir", "-o", exe_llir.to_str().unwrap()]);
    assert!(
        b1.status.success(),
        "compile llir failed: {}",
        String::from_utf8_lossy(&b1.stderr)
    );

    let b2 = tmp.run_llirc(&["src/app.llh", "-o", exe_llh.to_str().unwrap()]);
    assert!(
        b2.status.success(),
        "compile llh failed: {}",
        String::from_utf8_lossy(&b2.stderr)
    );

    let b3 = tmp.run_llirc(&["src/roundtrip.llir", "-o", exe_rt.to_str().unwrap()]);
    assert!(
        b3.status.success(),
        "compile roundtrip llir failed: {}",
        String::from_utf8_lossy(&b3.stderr)
    );

    let run_llir = Command::new(&exe_llir).output().unwrap();
    let run_llh = Command::new(&exe_llh).output().unwrap();
    let run_rt = Command::new(&exe_rt).output().unwrap();
    assert!(run_llir.status.success());
    assert!(run_llh.status.success());
    assert!(run_rt.status.success());
    assert_eq!(run_llir.stdout, run_llh.stdout);
    assert_eq!(run_llir.stdout, run_rt.stdout);
    assert_eq!(String::from_utf8_lossy(&run_llh.stdout).trim(), "29");

    // 6. Verify llirc convert --stdout and llirc fmt --stdout on .llh.
    let conv_stdout = tmp.run_llirc(&["convert", "src/app.llir", "--to", "human", "--stdout"]);
    assert!(
        conv_stdout.status.success(),
        "convert --stdout failed: {}",
        String::from_utf8_lossy(&conv_stdout.stderr)
    );
    assert!(String::from_utf8_lossy(&conv_stdout.stdout).contains("fn main() -> Int"));

    let fmt_llh = tmp.run_llirc(&["fmt", "src/app.llh", "--stdout"]);
    assert!(
        fmt_llh.status.success(),
        "fmt .llh --stdout failed: {}",
        String::from_utf8_lossy(&fmt_llh.stderr)
    );
    assert!(String::from_utf8_lossy(&fmt_llh.stdout).contains("fn main() -> Int"));
}
