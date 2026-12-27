# Watch Bells

> Computer time for seafarers

[![CI](https://github.com/euan-reid/watch-bells/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/euan-reid/watch-bells/actions/workflows/ci.yml)

Watch Bells makes your computer's time telling a little more nautical.
The app sits in your system tray and rings maritime ship's bells every
half hour, just like a real ship's chronometer.

## Installation

Download the latest release binary for your platform (macOS, Linux, or Windows)
from <https://www.watchbells.com/downloads/>, make it executable, and run it.
On most systems, you can add it to your startup applications to run automatically.
The same current release files are also available from
[GitHub Releases](https://github.com/euan-reid/watch-bells/releases).

### Platform-Specific Notes

**macOS:**

- The universal application supports both Apple silicon and Intel Macs
- Requires macOS 11 or later on Apple silicon, or macOS 10.13 or later on Intel
- Download the macOS `.zip`, unzip it, and drag `Watch Bells.app` to Applications
  if you want to keep it installed
- Tray icon will appear in the menu bar (top right) with no Dock icon
- To run at startup, add the application to System Settings → General → Login Items

**Linux:**

- Native downloads are available for x86-64 Intel/AMD and ARM64 systems.

- If 0.7.0 stops with a GTK error, upgrade to 0.7.2 or later. The Linux
  downloads now use D-Bus for the tray and no longer need GTK 3 or xdo.

- Run Watch Bells in your desktop session with the XCB, XKBCommon, and ALSA
  runtime libraries installed. The tray needs StatusNotifierItem support.
  KDE Plasma includes it. On GNOME, enable
  [AppIndicator and KStatusNotifierItem Support](https://extensions.gnome.org/extension/615/appindicator-support/).

- Make the file executable with `chmod +x watch-bells-linux-x86_64` and run
  `./watch-bells-linux-x86_64`. On ARM64, substitute `watch-bells-linux-aarch64`.
  The tray menu shows the application version.

- To build from source on Debian/Ubuntu, install:

  ```bash
  sudo apt install pkg-config libxcb1-dev libxkbcommon-dev libasound2-dev
  ```

- To build from source on Fedora/RHEL, install:

  ```bash
  sudo dnf install pkg-config libxcb-devel libxkbcommon-devel alsa-lib-devel
  ```

- PipeWire users building from source still need the ALSA development headers

**Windows:**

- Requires 64-bit Windows 10 or later on an Intel or AMD processor
- Tray icon will appear in the system tray (bottom right)
- The Windows build is packaged as a GUI app, so double-clicking it will not
  open a console window
- To run at startup, create a shortcut in `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup`

### Updates

Choose **Check for Updates…** in the bell menu, then reopen the menu to see
the result. If a new version is available, choose **Install … and Restart**.

Turn on **Check Automatically** to check at launch and once a day while
Watch Bells is running. It's off by default. You always decide when to install.

Watch Bells needs permission to write to its installation folder. If the
folder is read-only, use the [downloads page](https://www.watchbells.com/downloads/)
or your package manager. On macOS, move the app into Applications before
opening it. You may still need **Open Anyway** for the initial download.

If you're running a version older than 0.8.0, you'll need one more manual
download to get the update menu.

### Logging

INFO-level operational events, warnings, and errors are automatically saved
during ordinary GUI launches. The plain-text log is a forensic record of
low-volume activity; DEBUG and noisy routine activity are deliberately not
retained. Log locations are:

- macOS: `~/Library/Logs/Watch Bells/watch-bells.log`
- Windows: `%LOCALAPPDATA%\Watch Bells\watch-bells.log`
- Linux: `$XDG_STATE_HOME/watch-bells/watch-bells.log`, or
  `~/.local/state/watch-bells/watch-bells.log` when `XDG_STATE_HOME` is not set

The current log is rotated live and at startup when it exceeds approximately
512 KiB, retaining one previous `watch-bells.old.log` generation (roughly the
current file plus one previous generation). Rotation and logfile setup are
best effort; they never prevent the application from running.
When stderr is attached to a terminal, `INFO` and above are also printed there.
When `WATCH_BELLS_LOG` is set, `DEBUG` and above are printed for interactive
diagnostics, including GUI launches. DEBUG remains excluded from the persistent
INFO-and-above log.

## Development

Watch Bells is written in Rust for performance and cross-platform compatibility.

### Prerequisites

- [rustup](https://rustup.rs/); the checked-in toolchain file selects stable
  Rust with the formatting and Clippy components
- Git
- Linux only: `pkg-config` and the XCB, XKBCommon, and ALSA
  development packages listed above

### Building

```bash
git clone https://github.com/euan-reid/watch-bells.git
cd watch-bells
cargo build --release --locked
./target/release/watch-bells
```

The optimised release binary will be in `target/release/watch-bells`
(Unix/Linux) or `target/release/watch-bells.exe` (Windows).

On macOS, `cargo xtask package-macos` combines the Apple silicon and Intel
builds into a universal app. Run `cargo xtask help` for the options.

### Running Tests

Run the workspace tests and Clippy from the repository root.

```bash
cargo test --workspace --locked
cargo clippy --workspace --locked --all-targets -- -D warnings
```

GUI launches do not require stderr for diagnostics: INFO-level operational
events, warnings, and errors are retained in the local logfile described above.
Set `WATCH_BELLS_LOG` when debug-level interactive output is useful.

The scheduler tests cover the following behaviour.

- Each of the 7 watches (First, Middle, Morning, Forenoon,
  Afternoon, FirstDog, LastDog)
- Correct bell counts at every half-hour interval
- The Nore mutiny rule (LastDog never rings 5 bells:
  8-1-2-3-4-1-2-3 pattern)
- Tooltip formatting and next bell boundary calculations

#### Linux tray smoke test

CI runs the release executable on a virtual X display with a private D-Bus
session. A test watcher checks tray registration, reads the version, selects
Mute, and confirms the menu item is ticked. It then selects Quit and checks
that the app handled both commands and exited cleanly. The ordinary test
run skips this test.

On Debian or Ubuntu, install the build dependencies above, then run these
commands to reproduce the check locally.

```bash
sudo apt install dbus-daemon libx11-xcb1 libxcursor1 libxi6 \
  libxkbcommon-x11-0 xauth xvfb
xvfb-run -a dbus-run-session -- \
  cargo test --locked --release --test linux_tray -- --include-ignored
```

For a desktop check, launch the downloaded binary in Plasma. Confirm the bell
appears, the menu shows the current watch, Mute toggles, and Quit removes the
icon. The automated test cannot check how a desktop renders the tray.

### Code Structure

The main thread handles the tray icon and its menu. The scheduler keeps
track of the next half hour. Bell playback and updates run in the background
so the menu stays responsive.

## Release History

- 0.8.0
  - Install updates from the bell menu on macOS, Windows, and Linux
  - Add optional update checks at launch and once a day
- 0.7.3
  - Prevent missed bells and unnecessary warnings when the scheduler
    wakes a few milliseconds early
- 0.7.2
  - Fix the Linux startup crash in the 0.7.0 downloads by shipping the
    D-Bus tray introduced in 0.7.1
  - Test the Linux tray and check the release files before publication
- 0.7.1 (source only)
  - Switch the Linux tray from GTK 3 to D-Bus
  - Update dependencies to remove security advisories
- 0.7.0
  - Add persistent logging
- 0.6.0
  - Bundle app as GUI application on Windows to avoid console window popping up
  - Bundle app as .app on macOS for easier installation and startup management
- 0.5.1
  - Fix issues relating to system sleep and wake causing incorrect chimes at
  incorrect times
- 0.5.0
  - Complete rewrite in Rust for performance and cross-platform stability
  - Event-driven architecture replacing polling loop for responsive UI
  - Background scheduler thread for precise half-hour boundary detection
  - Real audio playback using system speakers (embedded WAV assets)
  - Comprehensive test suite (13 unit tests covering all watches and bell logic)
  - Optimized release binary: 3.6 MB on macOS with LTO + full optimization
  - Multi-platform hosted CI
- 0.4.1
  - Fix for Nore adjustments
- 0.4.0
  - Bell icon
  - Fix for dog watch name display (correctly show spaces instead
    of underscores, e.g. first dog vs first_dog)
- 0.3.0
  - Bundle sound files, allowing offline usage and avoiding load on freesound.org
- 0.2.0
  - Add mute toggle and hover text for current time
- 0.1.1
  - Correct off-by-one error in bell count
- 0.1.0
  - Initial release (Python)

## Acknowledgements

The ship's bell chimes are public domain and come from Sojan on freesound.org -
thank you to them

## Website

The [Watch Bells website](https://www.watchbells.com/) lives in
[`website/public/`](website/public/). See also
[Euan's project page](https://www.euanreid.com/projects/watch-bells/).

## Maintainers

Euan Reid – [@EuanReid](https://twitter.com/EuanReid)

## Contributing

1. Fork the repository (<https://github.com/euan-reid/watch-bells/fork>)
2. Create a feature branch (`git switch -c feature-stuffed-crust`)
3. Make some changes (`git commit -am 'Added stuffed crust'`)
4. Push to your repo (`git push origin feature-stuffed-crust`)
5. Create a pull request (<https://github.com/euan-reid/watch-bells/compare>)
