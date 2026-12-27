use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::Instant,
};

use super::*;
use update_manifest::signing;

const NEXT: &str = "100.1.2";

fn fixture(root: &Path, version: &str) -> (String, String) {
    for name in [MACOS, WINDOWS, LINUX_X64, LINUX_ARM64] {
        if !root.join(name).exists() {
            fs::write(root.join(name), name.as_bytes()).unwrap();
        }
    }
    let (key, public) = signing::generate_keypair().unwrap();
    let signed = signing::sign(root, version, &key, &public).unwrap();
    (signed, public)
}

#[test]
fn selects_only_supported_platforms() {
    assert_eq!(platform_file("macos", "aarch64"), Some(MACOS));
    assert_eq!(platform_file("macos", "x86_64"), Some(MACOS));
    assert_eq!(platform_file("windows", "x86_64"), Some(WINDOWS));
    assert_eq!(platform_file("linux", "x86_64"), Some(LINUX_X64));
    assert_eq!(platform_file("linux", "aarch64"), Some(LINUX_ARM64));
    assert_eq!(platform_file("linux", "arm"), None);
    assert_eq!(platform_file("windows", "aarch64"), None);
}

#[test]
fn requires_authentic_newer_release() {
    let dir = tempfile::tempdir().unwrap();
    for version in [CURRENT, "0.0.0"] {
        let (signed, public) = fixture(dir.path(), version);
        assert!(offer(signed.as_bytes(), &public, MACOS).unwrap().is_none());
    }
    let (signed, public) = fixture(dir.path(), NEXT);
    assert!(offer(signed.as_bytes(), &public, MACOS).unwrap().is_some());
    assert!(offer(signed.replace(NEXT, "101.0.0").as_bytes(), &public, MACOS).is_err());
    let (_, other) = signing::generate_keypair().unwrap();
    assert!(offer(signed.as_bytes(), &other, MACOS).is_err());
    assert!(offer(signed.as_bytes(), "", MACOS).is_err());
    assert!(offer(b"{}", &public, MACOS).is_err());
    assert!(offer(signed.as_bytes(), &public, "unknown").is_err());
}

fn local_client() -> ureq::Agent {
    ureq::Agent::config_builder()
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .new_agent()
}

// One request per listener. A real download exercises self_update's HTTP,
// checksumming, extraction, and native replacement paths.
fn serve(path: String, body: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut lines = BufReader::new(&socket).lines();
        assert_eq!(
            lines.next().unwrap().unwrap(),
            format!("GET {path} HTTP/1.1")
        );
        for line in lines {
            if line.unwrap().is_empty() {
                break;
            }
        }
        write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .unwrap();
        socket.write_all(&body).unwrap();
    });
    url
}

#[test]
fn standalone_downloads_keep_their_original_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let (signed, public) = fixture(dir.path(), NEXT);
    for file in [WINDOWS, LINUX_X64, LINUX_ARM64] {
        let installed = dir.path().join("installed");
        fs::write(&installed, b"previous").unwrap();
        let download = fs::read(dir.path().join(file)).unwrap();
        let url = serve(format!("/{NEXT}/{file}"), download.clone());
        let update = offer(signed.as_bytes(), &public, file).unwrap().unwrap();
        let status = update
            .builder(&url, local_client())
            .unwrap()
            .bin_install_path(&installed)
            .build()
            .unwrap()
            .update()
            .unwrap();
        assert!(status.is_updated());
        assert_eq!(fs::read(&installed).unwrap(), download);
    }
}

#[test]
fn corrupt_download_leaves_install_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let (signed, public) = fixture(dir.path(), NEXT);
    let installed = dir.path().join("installed");
    fs::write(&installed, "previous").unwrap();
    let update = offer(signed.as_bytes(), &public, LINUX_X64)
        .unwrap()
        .unwrap();
    let url = serve(format!("/{NEXT}/{LINUX_X64}"), vec![1; LINUX_X64.len()]);
    let result = update
        .builder(&url, local_client())
        .unwrap()
        .bin_install_path(&installed)
        .build()
        .unwrap()
        .update();
    assert!(
        matches!(result, Err(self_update::Error::ChecksumMismatch { .. })),
        "{result:?}"
    );
    assert_eq!(fs::read(&installed).unwrap(), b"previous");
}

#[test]
fn limits_manifest_size() {
    let url = serve(
        "/latest/manifest.json".into(),
        vec![0; MAX_MANIFEST_SIZE as usize + 1],
    );
    assert!(
        fetch(local_client(), &url, "", MACOS)
            .unwrap_err()
            .is::<ureq::Error>()
    );
}

#[cfg(target_os = "macos")]
fn bundle(dir: &Path, exe: &Path) -> PathBuf {
    let app = dir.join("Watch Bells.app");
    fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    fs::write(
        app.join("Contents/Info.plist"),
        r#"<?xml version="1.0"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>watch-bells</string>
<key>CFBundleIdentifier</key><string>com.euanreid.watch-bells.test</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>"#,
    )
    .unwrap();
    fs::copy(exe, app.join("Contents/MacOS/watch-bells")).unwrap();
    assert!(
        Command::new("codesign")
            .args(["--force", "--sign", "-", "--timestamp=none"])
            .arg(&app)
            .status()
            .unwrap()
            .success()
    );
    app
}

#[test]
fn native_update_and_restart() {
    // Only a disposable copy of this test harness may replace itself.
    const PROBE: &str = "WATCH_BELLS_UPDATE_TEST_DIRECTORY";
    let file = current_file().unwrap();
    if let Some(root) = env::var_os(PROBE) {
        let root = PathBuf::from(root);
        let exe = env::current_exe().unwrap().canonicalize().unwrap();
        assert!(exe.starts_with(root.join("installed").canonicalize().unwrap()));
        let (manifest, public) = fixture(&root, NEXT);
        let url = serve("/latest/manifest.json".into(), manifest.into_bytes());
        let update = fetch(local_client(), &url, &public, file).unwrap().unwrap();
        let url = serve(
            format!("/{NEXT}/{file}"),
            fs::read(root.join(file)).unwrap(),
        );
        let status = update
            .builder(&url, local_client())
            .unwrap()
            .build()
            .unwrap()
            .update()
            .unwrap();
        assert!(status.is_updated());
        self_update::restart::restart().unwrap();
    }

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let installed = root.join("installed");
    fs::create_dir(&installed).unwrap();
    let source = root.join("probe.rs");
    fs::write(
        &source,
        r#"fn main() { std::fs::write("restarted", b"ok").unwrap(); }"#,
    )
    .unwrap();
    let payload = root
        .join("probe")
        .with_extension(env::consts::EXE_EXTENSION);
    assert!(
        Command::new("rustc")
            .args(["--target", self_update::get_target()])
            .arg(&source)
            .arg("-o")
            .arg(&payload)
            .status()
            .unwrap()
            .success()
    );

    #[cfg(target_os = "macos")]
    let old = {
        let new = bundle(root, &payload);
        assert!(
            Command::new("ditto")
                .args(["-c", "-k", "--sequesterRsrc", "--keepParent"])
                .arg(new)
                .arg(root.join(file))
                .status()
                .unwrap()
                .success()
        );
        bundle(&installed, &env::current_exe().unwrap()).join("Contents/MacOS/watch-bells")
    };
    #[cfg(not(target_os = "macos"))]
    let old = {
        fs::rename(&payload, root.join(file)).unwrap();
        let old = installed.join(file);
        fs::copy(env::current_exe().unwrap(), &old).unwrap();
        old
    };
    let status = Command::new(old)
        .current_dir(root)
        .env(PROBE, root)
        .args([
            "--exact",
            "updates::tests::native_update_and_restart",
            "--nocapture",
        ])
        .status()
        .unwrap();
    assert!(status.success(), "updater exited with {status}");
    // On Windows restart spawns the replacement before exiting.
    let deadline = Instant::now() + Duration::from_secs(10);
    while fs::read(root.join("restarted")).as_deref().ok() != Some(b"ok") {
        assert!(Instant::now() < deadline, "new executable failed to run");
        thread::sleep(Duration::from_millis(25));
    }
}
