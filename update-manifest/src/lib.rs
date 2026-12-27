//! The signed update feed shared by the release tooling and Watch Bells.

use std::collections::BTreeMap;

use aws_lc_rs::signature;
use base64::{Engine, engine::general_purpose::STANDARD};
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

pub const MACOS: &str = "watch-bells-macos-universal.zip";
pub const WINDOWS: &str = "watch-bells-windows-x86_64.exe";
pub const LINUX_X64: &str = "watch-bells-linux-x86_64";
pub const LINUX_ARM64: &str = "watch-bells-linux-aarch64";
const FILES: [&str; 4] = [MACOS, WINDOWS, LINUX_X64, LINUX_ARM64];
const SCHEMA: u8 = 1;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// Keep the exact bytes that were signed. Never reserialise data from the
// network to verify it, or act on any of its fields before verification.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<'a> {
    #[serde(borrow)]
    manifest: &'a RawValue,
    signature: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    schema: u8,
    pub version: Version,
    pub artifacts: BTreeMap<String, Artifact>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    pub size: u64,
    pub sha256: String,
}

pub fn verify(bytes: &[u8], public_key: &str) -> Result<Manifest> {
    let envelope: Envelope<'_> = serde_json::from_slice(bytes)?;
    let key = signature::UnparsedPublicKey::new(&signature::ED25519, STANDARD.decode(public_key)?);
    key.verify(
        envelope.manifest.get().as_bytes(),
        &STANDARD.decode(envelope.signature)?,
    )
    .map_err(|_| "invalid Watch Bells update signature")?;
    let manifest: Manifest = serde_json::from_str(envelope.manifest.get())?;
    if manifest.schema != SCHEMA
        || !manifest.version.pre.is_empty()
        || !manifest.version.build.is_empty()
    {
        return Err("unsupported update manifest or unstable version".into());
    }
    if manifest.artifacts.len() != FILES.len()
        || !FILES
            .iter()
            .all(|name| manifest.artifacts.contains_key(*name))
        || manifest.artifacts.values().any(|file| {
            file.size == 0
                || file.sha256.len() != 64
                || !file.sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
    {
        return Err("invalid Watch Bells update file list".into());
    }
    Ok(manifest)
}

#[cfg(feature = "signing")]
pub mod signing {
    use super::*;
    use aws_lc_rs::digest;
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
    use std::{fs, path::Path};

    pub fn generate_keypair() -> Result<(String, String)> {
        let key = Ed25519KeyPair::generate()?;
        let secret = key.to_pkcs8()?;
        Ok((
            STANDARD.encode(secret.as_ref()),
            STANDARD.encode(key.public_key()),
        ))
    }

    pub fn sign(
        directory: &Path,
        version: &str,
        private_key: &str,
        public_key: &str,
    ) -> Result<String> {
        let secret = STANDARD
            .decode(private_key.trim())
            .map_err(|_| "invalid update signing key")?;
        let key = Ed25519KeyPair::from_pkcs8(&secret).map_err(|_| "invalid update signing key")?;
        if STANDARD.encode(key.public_key()) != public_key {
            return Err(
                "the update signing key does not match the public key embedded in this release"
                    .into(),
            );
        }
        let mut artifacts = BTreeMap::new();
        for name in FILES {
            let bytes = fs::read(directory.join(name))?;
            artifacts.insert(
                name.to_owned(),
                Artifact {
                    size: bytes.len() as u64,
                    sha256: hex::encode(digest::digest(&digest::SHA256, &bytes)),
                },
            );
        }
        let manifest = serde_json::value::to_raw_value(&Manifest {
            schema: SCHEMA,
            version: Version::parse(version)?,
            artifacts,
        })?;
        let envelope = serde_json::to_string(&Envelope {
            signature: STANDARD.encode(key.sign(manifest.get().as_bytes())),
            manifest: &manifest,
        })?;
        verify(envelope.as_bytes(), public_key)?;
        Ok(envelope)
    }
}
