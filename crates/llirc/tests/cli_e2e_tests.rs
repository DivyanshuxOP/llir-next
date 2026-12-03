use std::fs;
use std::path::Path;
use std::process::Command;

#[test]
fn test_cli_version_flag() {
    let output = Command::new("cargo")
        .args(["run", "-p", "llirc", "--", "--version"])
        .output()
        .expect("failed to execute process");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success());
    assert!(stdout.contains("llirc 1.0.0"));
}

#[test]
fn test_cli_compile_source_file_to_exe() {
    let test_src = "target/test_server.llir";
    let test_out = "target/test_server.exe";
    let _ = fs::create_dir_all("target");
    fs::write(test_src, "(Ret 0)").unwrap();

    let output = Command::new("cargo")
        .args(["run", "-p", "llirc", "--", test_src, "-o", test_out])
        .output()
        .expect("failed to run llirc");

    assert!(output.status.success());
    assert!(Path::new(test_out).exists());

    let _ = fs::remove_file(test_src);
    let _ = fs::remove_file(test_out);
}

#[test]
fn test_cli_run_scripting_mode() {
    let script_path = "target/test_script.llir";
    let _ = fs::create_dir_all("target");
    fs::write(script_path, "(P \"Hello from LLIR script!\\n\")(Ret 0)").unwrap();

    let output = Command::new("cargo")
        .args(["run", "-p", "llirc", "--", "run", script_path])
        .output()
        .expect("failed to execute process");

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success());
    assert!(stdout.contains("Hello from LLIR script!"));

    let _ = fs::remove_file(script_path);
}

#[test]
fn test_cli_help_lists_watch_mode() {
    let output = Command::new("cargo")
        .args(["run", "-p", "llirc", "--", "--help"])
        .output()
        .expect("failed to execute llirc --help");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success());
    assert!(
        stdout.contains("watch"),
        "Help should list watch mode: {}",
        stdout
    );
}

#[test]
fn test_cli_error_reports_line_col() {
    let bad_path = "target/test_bad_line_col.llir";
    let _ = fs::create_dir_all("target");
    fs::write(bad_path, "(Set ok 1)\n(Set bad (+ 1 \"nope\"))").unwrap();

    let output = Command::new("cargo")
        .args(["run", "-p", "llirc", "--", bad_path])
        .output()
        .expect("failed to execute llirc");
    let _ = fs::remove_file(bad_path);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("2:1:"),
        "Expected 2:1 location in stderr: {}",
        stderr
    );
}
