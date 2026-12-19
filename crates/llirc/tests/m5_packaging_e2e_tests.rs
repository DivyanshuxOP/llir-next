use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

fn python_bin() -> &'static str {
    if cfg!(windows) {
        "python"
    } else {
        "python3"
    }
}

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    listener.local_addr().unwrap().port()
}

fn send_http(port: u16, req: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut stream = loop {
        match TcpStream::connect(("127.0.0.1", port)) {
            Ok(s) => break s,
            Err(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(25)),
            Err(e) => panic!("failed to connect to 127.0.0.1:{port}: {e}"),
        }
    };
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream.write_all(req.as_bytes()).unwrap();
    let mut buf = String::new();
    let _ = stream.read_to_string(&mut buf);
    buf
}

#[test]
fn test_m5_packaged_web_app_from_clean_install_dir() {
    let port = free_port();
    let dir = PathBuf::from(format!("target/test_m5_pkg_web_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    let pkg_script = repo_root.join("scripts/package_app.py");

    let app_llir = dir.join("web_app.llir");
    let app_bin = dir.join(if cfg!(windows) {
        "web_app.exe"
    } else {
        "web_app"
    });
    let zip_path = dir.join("web_app.zip");
    let install_dir = dir.join("installed_web");

    fs::write(
        &app_llir,
        format!(
            r#"(Import "std/http.llir")
(Serve "127.0.0.1" {port}
    (Route "GET" "/health"
        (Call http_json_val 200 (M "ok" 1 "svc" "m5_pkg")))
    (Route "*" "/*"
        (Call http_not_found "not found")))
"#
        ),
    )
    .unwrap();

    let build = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args([
            app_llir.to_str().unwrap(),
            "--cap=net",
            "-o",
            app_bin.to_str().unwrap(),
        ])
        .output()
        .expect("compile web app");
    assert!(
        build.status.success(),
        "compile failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let py = python_bin();
    let pkg_build = Command::new(py)
        .args([
            pkg_script.to_str().unwrap(),
            "build",
            "--kind",
            "web",
            "--binary",
            app_bin.to_str().unwrap(),
            "--output",
            zip_path.to_str().unwrap(),
        ])
        .output()
        .expect("package web app");
    assert!(
        pkg_build.status.success(),
        "package build failed: {}",
        String::from_utf8_lossy(&pkg_build.stderr)
    );

    let pkg_verify = Command::new(py)
        .args([
            pkg_script.to_str().unwrap(),
            "verify",
            zip_path.to_str().unwrap(),
        ])
        .output()
        .expect("verify web package");
    assert!(pkg_verify.status.success());

    let pkg_install = Command::new(py)
        .args([
            pkg_script.to_str().unwrap(),
            "install",
            zip_path.to_str().unwrap(),
            "--prefix",
            install_dir.to_str().unwrap(),
        ])
        .output()
        .expect("install web package");
    assert!(
        pkg_install.status.success(),
        "install failed: {}",
        String::from_utf8_lossy(&pkg_install.stderr)
    );

    let installed_bin = fs::canonicalize(install_dir.join(app_bin.file_name().unwrap()))
        .expect("canonicalize installed web app");
    let mut child = Command::new(&installed_bin)
        .current_dir(&install_dir)
        .spawn()
        .expect("launch installed web app");

    let resp = send_http(
        port,
        "GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    let _ = child.kill();
    let _ = child.wait();

    assert!(resp.contains("200 OK"), "resp={resp}");
    assert!(resp.contains("\"svc\":\"m5_pkg\""), "resp={resp}");

    let pkg_uninstall = Command::new(py)
        .args([
            pkg_script.to_str().unwrap(),
            "uninstall",
            "--prefix",
            install_dir.to_str().unwrap(),
        ])
        .output()
        .expect("uninstall web package");
    assert!(pkg_uninstall.status.success());
    assert!(!install_dir.exists(), "install_dir should be removed");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_m5_packaged_desktop_app_from_clean_install_dir() {
    let dir = PathBuf::from(format!("target/test_m5_pkg_desk_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    let pkg_script = repo_root.join("scripts/package_app.py");
    let desk_llir = repo_root.join("examples/m5_desktop.llir");
    let desk_bin = dir.join(if cfg!(windows) {
        "m5_desktop.exe"
    } else {
        "m5_desktop"
    });
    let zip_path = dir.join("m5_desktop.zip");
    let install_dir = dir.join("installed_desktop");

    let build = Command::new(env!("CARGO_BIN_EXE_llirc"))
        .args([
            desk_llir.to_str().unwrap(),
            "--cap=ffi,env",
            "-o",
            desk_bin.to_str().unwrap(),
        ])
        .output()
        .expect("compile m5_desktop");
    assert!(
        build.status.success(),
        "compile failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let host_sdl = std::env::var("LLIR_SDL3_PATH")
        .ok()
        .filter(|p| Path::new(p).exists())
        .or_else(|| {
            let win_steam = r"C:\Program Files (x86)\Steam\SDL3.dll";
            if cfg!(windows) && Path::new(win_steam).exists() {
                Some(win_steam.to_string())
            } else {
                None
            }
        });

    let Some(sdl_path) = host_sdl else {
        // Still verify packaging/install/uninstall mechanics cleanly when host lacks SDL3.
        let dummy_sdl = dir.join("dummy_sdl");
        fs::write(&dummy_sdl, b"sdl").unwrap();
        let py = python_bin();
        assert!(Command::new(py)
            .args([
                pkg_script.to_str().unwrap(),
                "build",
                "--kind",
                "desktop",
                "--binary",
                desk_bin.to_str().unwrap(),
                "--sdl",
                dummy_sdl.to_str().unwrap(),
                "--output",
                zip_path.to_str().unwrap(),
            ])
            .status()
            .unwrap()
            .success());
        assert!(Command::new(py)
            .args([
                pkg_script.to_str().unwrap(),
                "install",
                zip_path.to_str().unwrap(),
                "--prefix",
                install_dir.to_str().unwrap(),
            ])
            .status()
            .unwrap()
            .success());
        assert!(Command::new(py)
            .args([
                pkg_script.to_str().unwrap(),
                "uninstall",
                "--prefix",
                install_dir.to_str().unwrap(),
            ])
            .status()
            .unwrap()
            .success());
        let _ = fs::remove_dir_all(&dir);
        return;
    };

    let py = python_bin();
    assert!(Command::new(py)
        .args([
            pkg_script.to_str().unwrap(),
            "build",
            "--kind",
            "desktop",
            "--binary",
            desk_bin.to_str().unwrap(),
            "--sdl",
            &sdl_path,
            "--output",
            zip_path.to_str().unwrap(),
        ])
        .status()
        .unwrap()
        .success());
    assert!(Command::new(py)
        .args([
            pkg_script.to_str().unwrap(),
            "install",
            zip_path.to_str().unwrap(),
            "--prefix",
            install_dir.to_str().unwrap(),
        ])
        .status()
        .unwrap()
        .success());

    let launch_bin = fs::canonicalize(if cfg!(windows) {
        install_dir.join("m5_desktop.exe")
    } else {
        install_dir.join("run.sh")
    })
    .expect("canonicalize launch_bin");
    let run = Command::new(&launch_bin)
        .current_dir(&install_dir)
        .env_remove("LLIR_SDL3_PATH")
        .env("LLIR_SDL3_HIDDEN", "1")
        .env("LLIR_SDL3_MAX_FRAMES", "3")
        .output()
        .expect("run installed m5_desktop");
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(
        run.status.success(),
        "installed m5_desktop failed: stdout={stdout}, stderr={}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(stdout.contains("M5_DESKTOP_OK frames=3"), "stdout={stdout}");

    assert!(Command::new(py)
        .args([
            pkg_script.to_str().unwrap(),
            "uninstall",
            "--prefix",
            install_dir.to_str().unwrap(),
        ])
        .status()
        .unwrap()
        .success());
    assert!(!install_dir.exists());

    let _ = fs::remove_dir_all(&dir);
}
