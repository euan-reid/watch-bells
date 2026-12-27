use std::{
    fs, io,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use log::{error, info};
use tray_icon::menu::{CheckMenuItem, MenuItem};
use winit::event_loop::{ControlFlow, EventLoopProxy};

use super::{Offer, PUBLIC_KEY, check, current_file};
use crate::UserEvent;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const CHECK: &str = "Check for Updates…";

#[derive(Debug)]
pub enum State {
    Idle,
    Checking,
    Current,
    Available(Offer),
    Installing,
    Installed,
    Failed(&'static str),
}

impl State {
    fn label(&self) -> String {
        match self {
            Self::Idle => CHECK.into(),
            Self::Checking => "Checking for Updates…".into(),
            Self::Current => "Up to Date · Check Again".into(),
            Self::Available(offer) => format!("Install {} and Restart", offer.version),
            Self::Installing => "Installing Update…".into(),
            Self::Installed => "Updated · Restart Watch Bells".into(),
            Self::Failed(reason) => format!("{reason} · Check Again"),
        }
    }

    fn can_check(&self) -> bool {
        matches!(
            self,
            Self::Idle | Self::Current | Self::Available(_) | Self::Failed(_)
        )
    }
}

pub struct UpdateMenu {
    pub action: MenuItem,
    pub automatic: CheckMenuItem,
    state: State,
    preference: Option<PathBuf>,
    next_check: Option<Instant>,
    configured: bool,
}

impl UpdateMenu {
    pub fn new() -> Self {
        let configured = PUBLIC_KEY.is_some_and(|key| !key.is_empty()) && current_file().is_some();
        let preference = dirs::config_dir()
            .filter(|path| path.is_absolute())
            .map(|path| path.join("watch-bells").join("automatic-updates"));
        let enabled = configured && preference.as_ref().is_some_and(|path| path.is_file());
        Self {
            action: MenuItem::new(CHECK, configured, None),
            automatic: CheckMenuItem::new(
                "Check Automatically",
                configured && preference.is_some(),
                enabled,
                None,
            ),
            state: State::Idle,
            preference,
            next_check: enabled.then(Instant::now),
            configured,
        }
    }

    pub fn installing(&self) -> bool {
        matches!(self.state, State::Installing)
    }

    pub fn toggle(&mut self) {
        let Some(path) = self.preference.as_ref().filter(|_| self.configured) else {
            return;
        };
        let enabled = self.next_check.is_none();
        match save_preference(path, enabled) {
            Ok(()) => self.next_check = enabled.then(Instant::now),
            Err(err) => error!("Could not save update preference: {err}"),
        }
        self.automatic.set_checked(self.next_check.is_some());
    }

    pub fn schedule(&mut self, proxy: &EventLoopProxy<UserEvent>) -> ControlFlow {
        if self.state.can_check()
            && let Some(when) = self.next_check
        {
            if when > Instant::now() {
                return ControlFlow::WaitUntil(when);
            }
            // A scheduled refresh must never accept a pending offer.
            self.start(proxy, None);
        }
        ControlFlow::Wait
    }

    pub fn select(&mut self, proxy: &EventLoopProxy<UserEvent>) {
        if !self.configured {
            return;
        }
        let offer = match &self.state {
            State::Available(offer) => Some(offer.clone()),
            State::Installed => return restart(),
            state if state.can_check() => None,
            _ => return,
        };
        self.start(proxy, offer);
    }

    fn start(&mut self, proxy: &EventLoopProxy<UserEvent>, offer: Option<Offer>) {
        self.next_check = self.next_check.map(|_| Instant::now() + DAY);
        self.set(if offer.is_some() {
            State::Installing
        } else {
            State::Checking
        });
        let proxy = proxy.clone();
        if let Err(err) = thread::Builder::new()
            .name("updates".into())
            .spawn(move || {
                let state = match offer {
                    Some(offer) => install(offer),
                    None => match check() {
                        Ok(Some(offer)) => State::Available(offer),
                        Ok(None) => State::Current,
                        Err(err) => {
                            error!("Update check failed: {err}");
                            State::Failed("Check Failed")
                        }
                    },
                };
                let _ = proxy.send_event(UserEvent::Update(state));
            })
        {
            error!("Could not start updater: {err}");
            self.set(State::Failed("Updater Unavailable"));
        }
    }

    pub fn set(&mut self, state: State) {
        self.action.set_text(state.label());
        self.action
            .set_enabled(!matches!(state, State::Checking | State::Installing));
        self.state = state;
        if matches!(self.state, State::Installed) {
            restart();
        }
    }
}

fn restart() {
    info!("Restarting after update");
    let Err(err) = self_update::restart::restart();
    error!("Updated Watch Bells but could not restart: {err}");
}

fn install(offer: Offer) -> State {
    use self_update::Error;
    info!("Installing Watch Bells {}", offer.version);
    match offer.install() {
        Ok(()) => State::Installed,
        Err(err) => {
            error!("Update failed: {err}");
            State::Failed(match err {
                Error::InstallPathNotWritable { .. } => "Folder Is Read-Only",
                Error::NoAppBundle { .. } | Error::AppTranslocated { .. } => {
                    "Move App to Applications"
                }
                _ => "Install Failed",
            })
        }
    }
}

fn save_preference(path: &Path, enabled: bool) -> io::Result<()> {
    if enabled {
        fs::create_dir_all(path.parent().unwrap())?;
        match fs::File::create_new(path) {
            Ok(_) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists && path.is_file() => Ok(()),
            Err(err) => Err(err),
        }
    } else {
        match fs::remove_file(path) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_checks_require_persistent_opt_in() {
        let directory = tempfile::tempdir().unwrap();
        let preference = directory.path().join("watch-bells/automatic-updates");
        assert!(!preference.is_file());
        for enabled in [true, true, false, false] {
            save_preference(&preference, enabled).unwrap();
            assert_eq!(preference.is_file(), enabled);
        }
    }
}
