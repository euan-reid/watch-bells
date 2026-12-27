//! Exercise the release executable on a private session bus, with no desktop shell.
#![cfg(target_os = "linux")]

use std::{
    collections::HashMap,
    error::Error,
    fs,
    process::{Child, Command},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use zbus::{
    Proxy,
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

const TIMEOUT: Duration = Duration::from_secs(10);

// Let the app tell us where its tray lives, just as it would tell Plasma.
struct Watcher(mpsc::Sender<String>);

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    fn register_status_notifier_item(&self, service: String) {
        let _ = self.0.send(service);
    }
}

struct App(Child);

impl Drop for App {
    fn drop(&mut self) {
        // Reap the child even if a D-Bus call or assertion failed.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "requires a private D-Bus session and an X display"]
fn linux_tray() -> Result<(), Box<dyn Error>> {
    futures_lite::future::block_on(async {
        let (sender, registration) = mpsc::channel();
        let bus = zbus::connection::Builder::session()?
            .method_timeout(TIMEOUT)
            .serve_at("/StatusNotifierWatcher", Watcher(sender))?
            .name("org.kde.StatusNotifierWatcher")?
            .build()
            .await?;

        let state = tempfile::tempdir()?;
        let mut app = App(Command::new(env!("CARGO_BIN_EXE_watch-bells"))
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("WAYLAND_SOCKET")
            .env("XDG_STATE_HOME", state.path())
            .env("XDG_CONFIG_HOME", state.path())
            .env("WATCH_BELLS_LOG", "1")
            .spawn()?);

        let service = registration
            .recv_timeout(TIMEOUT)
            .expect("Watch Bells did not register a tray icon");
        let tray = Proxy::new(
            &bus,
            service.as_str(),
            "/StatusNotifierItem",
            "org.kde.StatusNotifierItem",
        )
        .await?;
        assert_eq!(tray.get_property::<String>("Status").await?, "Active");
        let path: OwnedObjectPath = tray.get_property("Menu").await?;
        let menu = Proxy::new(
            &bus,
            service.as_str(),
            path.as_str(),
            "com.canonical.dbusmenu",
        )
        .await?;

        // Empty IDs request all entries. Menu positions and IDs can change.
        let items: Vec<(i32, HashMap<String, OwnedValue>)> = menu
            .call(
                "GetGroupProperties",
                &(Vec::<i32>::new(), vec!["label", "toggle-state"]),
            )
            .await?;
        let item = |label: &str| {
            items
                .iter()
                .find(|(_, props)| {
                    props.get("label").and_then(|v| <&str>::try_from(v).ok()) == Some(label)
                })
                .unwrap_or_else(|| panic!("missing tray item {label}"))
        };
        item(concat!("Watch Bells ", env!("CARGO_PKG_VERSION")));
        item("Check for Updates…");
        let (_, auto) = item("Check Automatically");
        assert_eq!(i32::try_from(&auto["toggle-state"])?, 0);
        let (mute, props) = item("Mute");
        assert_eq!(i32::try_from(&props["toggle-state"])?, 0);
        let click = |id: i32| (id, "clicked", Value::from(0i32), 0u32);
        let () = menu.call("Event", &click(*mute)).await?;
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let checked: OwnedValue = menu.call("GetProperty", &(*mute, "toggle-state")).await?;
            if i32::try_from(checked)? == 1 {
                break;
            }
            assert!(Instant::now() < deadline, "Mute stayed unchecked");
            thread::sleep(Duration::from_millis(25));
        }

        // Quit can close the connection before the menu sends a reply.
        menu.call_noreply("Event", &click(item("Quit").0)).await?;
        let deadline = Instant::now() + TIMEOUT;
        let status = loop {
            if let Some(status) = app.0.try_wait()? {
                break status;
            }
            assert!(Instant::now() < deadline, "Quit did not stop Watch Bells");
            thread::sleep(Duration::from_millis(25));
        };
        assert!(status.success(), "Watch Bells exited with {status}");
        let log = fs::read_to_string(state.path().join("watch-bells/watch-bells.log"))?;
        assert!(log.contains("Muted: true"), "Mute did not reach the app");
        assert!(log.contains("Quit selected"), "Quit did not reach the app");
        Ok(())
    })
}
