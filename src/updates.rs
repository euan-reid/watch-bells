//! Accept one signed offer. The subsequent installation uses that exact release,
//! even if the website publishes another version while the menu is open.

pub mod menu;

#[cfg(test)]
mod tests;

use std::{env, time::Duration};

use self_update::{Checksum, Release, ReleaseAsset, ReleaseSource, backends::custom};
use semver::Version;
use update_manifest::{Artifact, LINUX_ARM64, LINUX_X64, MACOS, WINDOWS};

const DOWNLOADS: &str = "https://www.watchbells.com/downloads";
const PUBLIC_KEY: Option<&str> = option_env!("WATCH_BELLS_UPDATE_PUBLIC_KEY");
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const MAX_MANIFEST_SIZE: u64 = 16 * 1024;

fn platform_file(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("macos", "aarch64" | "x86_64") => Some(MACOS),
        ("windows", "x86_64") => Some(WINDOWS),
        ("linux", "x86_64") => Some(LINUX_X64),
        ("linux", "aarch64") => Some(LINUX_ARM64),
        _ => None,
    }
}

fn current_file() -> Option<&'static str> {
    platform_file(env::consts::OS, env::consts::ARCH)
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(timeout))
        .max_redirects(0)
        .build()
        .new_agent()
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Debug, Clone)]
pub struct Offer {
    version: Version,
    file: &'static str,
    artifact: Artifact,
}

fn check() -> Result<Option<Offer>> {
    let public_key = PUBLIC_KEY.ok_or("missing update public key")?;
    let file = current_file().ok_or("no download for this platform")?;
    fetch(agent(Duration::from_secs(15)), DOWNLOADS, public_key, file)
}

fn fetch(
    client: ureq::Agent,
    base: &str,
    public_key: &str,
    file: &'static str,
) -> Result<Option<Offer>> {
    let mut response = client
        .get(format!("{base}/latest/manifest.json"))
        .header("Cache-Control", "no-cache")
        .call()?;
    if !response.status().is_success() {
        return Err(format!("update check returned {}", response.status()).into());
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_MANIFEST_SIZE)
        .read_to_vec()?;
    offer(&bytes, public_key, file)
}

fn offer(bytes: &[u8], public_key: &str, file: &'static str) -> Result<Option<Offer>> {
    let mut manifest = update_manifest::verify(bytes, public_key)?;
    if manifest.version <= Version::parse(CURRENT)? {
        return Ok(None);
    }
    let artifact = manifest
        .artifacts
        .remove(file)
        .ok_or("missing platform download")?;
    Ok(Some(Offer {
        version: manifest.version,
        file,
        artifact,
    }))
}

// Use a custom source so self_update never fetches an unsigned listing.
// The URL is derived from the signed stable version and a local filename.
struct Selected(Release);

impl ReleaseSource for Selected {
    fn get_releases(&self) -> self_update::Result<Vec<Release>> {
        Ok(vec![self.0.clone()])
    }
}

impl Offer {
    fn builder(
        &self,
        base: &str,
        client: ureq::Agent,
    ) -> self_update::Result<custom::UpdateBuilder> {
        let url = format!("{base}/{}/{}", self.version, self.file);
        let release = Release::builder()
            .version(self.version.to_string())
            .asset(ReleaseAsset::new(self.file, url))
            .build()?;
        let mut builder = custom::Update::configure();
        builder
            .source(Selected(release))
            .current_version(CURRENT)
            .target(self.file)
            // Keep the temporary extracted file distinct from the raw download.
            .bin_name("watch-bells")
            .ureq_agent(client)
            .check_install_path_writable(true)
            .max_download_size(self.artifact.size)
            .verify_checksum(Checksum::Sha256(self.artifact.sha256.clone()))
            .show_output(false)
            .no_confirm(true);
        if self.file == MACOS {
            builder.bundle_path_in_archive("Watch Bells.app");
            #[cfg(target_os = "macos")]
            builder.verify_binary(verify_app);
        }
        Ok(builder)
    }

    fn install(self) -> self_update::Result<()> {
        let updater = self
            .builder(DOWNLOADS, agent(Duration::from_secs(120)))?
            .build()?;
        if !updater.update()?.is_updated() {
            return Err(self_update::Error::verification_rejected(
                "release is no longer newer",
            ));
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
fn verify_app(bundle: &std::path::Path) -> self_update::Result<()> {
    use std::process::Command;
    if !bundle.join("Contents/MacOS/watch-bells").is_file()
        || !Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(bundle)
            .output()?
            .status
            .success()
    {
        return Err(self_update::Error::verification_rejected(
            "invalid Watch Bells application bundle",
        ));
    }
    Ok(())
}
