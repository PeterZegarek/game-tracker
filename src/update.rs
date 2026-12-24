//! Updating the app from its releases on GitHub. Each release carries the
//! installer, `update.json` (which version, which file, its size and SHA-256)
//! and `update.json.sig`, an `ssh-keygen -Y sign` signature of update.json.
//! Nothing is offered or run unless that signature matches the public key
//! built into the app, so a changed or swapped file is refused.

use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use ssh_key::{PublicKey, SshSig};

/// Where releases are published. To publish installers from another
/// repository, change this line and the publish step in windows-installer.yml.
pub const RELEASES: &str = "https://github.com/PeterZegarek/game-tracker/releases";

/// The public half of the signing key. No key in it means no update checks.
const PUBLIC_KEY: &str = include_str!("../assets/update-key.pub");

/// What signatures are made for (`ssh-keygen -n`), so one made with the same
/// key for something else can't pass as an update.
const NAMESPACE: &str = "game-tracker-update";

/// Far more than the installer needs; a bigger download is a mistake.
const MAX_SIZE: u64 = 200 * 1024 * 1024;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A newer version: the contents of update.json.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    pub file: String,
    pub size: u64,
    pub sha256: String,
}

fn parts(version: &str) -> Option<[u32; 3]> {
    let numbers: Vec<u32> = version.split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    numbers.try_into().ok()
}

fn newer(version: &str, than: &str) -> bool {
    matches!((parts(version), parts(than)), (Some(a), Some(b)) if a > b)
}

/// Reads update.json, but only if `key` signed exactly these bytes.
fn read_signed(manifest: &[u8], signature: &str, key: &str) -> Result<Release, String> {
    let key = PublicKey::from_openssh(key.trim()).map_err(|e| format!("bad public key: {e}"))?;
    let signature = SshSig::from_pem(signature).map_err(|e| format!("bad signature: {e}"))?;
    key.verify(NAMESPACE, manifest, &signature).map_err(|_| "the signature doesn't match".to_string())?;
    let release: Release = serde_json::from_slice(manifest).map_err(|e| e.to_string())?;
    let plain = |s: &str| !s.starts_with('.') && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if parts(&release.version).is_none() || !plain(&release.file) || !release.file.ends_with(".exe") || release.size > MAX_SIZE {
        return Err("update.json doesn't make sense".into());
    }
    Ok(release)
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        // Between two pieces, not for the whole download.
        .read_timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())
}

/// The newest release if it's newer than this one. Any trouble, such as being
/// offline, counts as "nothing new": the next launch asks again.
pub async fn check() -> Option<Release> {
    if !cfg!(windows) || PUBLIC_KEY.trim().is_empty() {
        return None;
    }
    let client = client().ok()?;
    let get = async |name: &str| {
        let response = client.get(format!("{RELEASES}/latest/download/{name}")).timeout(Duration::from_secs(30)).send().await.ok()?;
        response.error_for_status().ok()?.text().await.ok()
    };
    let manifest = get("update.json").await?;
    let signature = get("update.json.sig").await?;
    let release = read_signed(manifest.as_bytes(), &signature, PUBLIC_KEY).ok()?;
    newer(&release.version, VERSION).then_some(release)
}

/// Holds the downloaded installer until the next launch clears it.
fn folder() -> PathBuf {
    std::env::temp_dir().join("GameTracker-update")
}

pub fn clean_up() {
    let _ = std::fs::remove_dir_all(folder());
}

/// Downloads the installer and checks it against the signed size and hash.
/// `progress` gets the percentage so far.
pub async fn download(release: &Release, mut progress: impl FnMut(u64)) -> Result<PathBuf, String> {
    let lost = |_| "The download stopped. Check your connection.".to_string();
    let url = format!("{RELEASES}/download/v{}/{}", release.version, release.file);
    let mut response = client()?.get(url).send().await.map_err(lost)?.error_for_status().map_err(lost)?;
    let mut bytes = Vec::new();
    let mut shown = 0;
    while let Some(piece) = response.chunk().await.map_err(lost)? {
        bytes.extend_from_slice(&piece);
        if bytes.len() as u64 > release.size {
            break;
        }
        let percent = bytes.len() as u64 * 100 / release.size.max(1);
        if percent != shown {
            shown = percent;
            progress(percent);
        }
    }
    if !matches(&bytes, release) {
        return Err("The download isn't the file that was published, so it wasn't used.".into());
    }
    let path = folder().join(&release.file);
    std::fs::create_dir_all(folder()).and_then(|_| std::fs::write(&path, &bytes)).map_err(|e| format!("Couldn't save the download: {e}"))?;
    Ok(path)
}

fn matches(bytes: &[u8], release: &Release) -> bool {
    let hash: String = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
    bytes.len() as u64 == release.size && hash == release.sha256.to_lowercase()
}

/// Starts the installer. It waits for this app to close, replaces it and
/// opens the new one with `--updated=<version>` (installer/windows.nsi).
pub fn install(installer: &std::path::Path) -> Result<(), String> {
    std::process::Command::new(installer)
        .args(["/S", "/UPDATE"])
        .spawn()
        .map(drop)
        .map_err(|e| format!("Couldn't start the installer: {e}"))
}

/// How the update that just reopened the app went, if one did.
pub fn just_updated() -> Option<Result<String, String>> {
    let wanted = std::env::args().find_map(|a| a.strip_prefix("--updated=").map(str::to_string))?;
    Some(if wanted == VERSION {
        Ok(format!("Updated to {VERSION}"))
    } else {
        Err(format!("The update to {wanted} didn't install. You still have {VERSION}."))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Signed with ssh-keygen and a throwaway key whose private half is gone.
    const KEY: &str = include_str!("../assets/tests/update/key.pub");
    const OTHER_KEY: &str = include_str!("../assets/tests/update/other.pub");
    const MANIFEST: &str = include_str!("../assets/tests/update/update.json");
    const SIGNATURE: &str = include_str!("../assets/tests/update/update.json.sig");
    const OTHER_USE: &str = include_str!("../assets/tests/update/other-use.sig");

    #[test]
    fn the_built_in_key_can_be_read() {
        assert!(PublicKey::from_openssh(PUBLIC_KEY.trim()).is_ok());
    }

    #[test]
    fn only_versions_that_are_newer_count() {
        assert!(newer("0.7.1", "0.7.0") && newer("0.10.0", "0.9.9") && newer("1.0.0", "0.99.0"));
        assert!(!newer("0.7.0", "0.7.0") && !newer("0.6.9", "0.7.0"));
        assert!(!newer("0.8", "0.7.0") && !newer("0.8.0-beta", "0.7.0") && !newer("", "0.7.0"));
    }

    #[test]
    fn only_what_the_key_signed_is_read() {
        let release = read_signed(MANIFEST.as_bytes(), SIGNATURE, KEY).unwrap();
        assert_eq!((release.version.as_str(), release.size), ("0.7.1", 5));
        let changed = MANIFEST.replace("0.7.1", "0.9.1");
        assert!(read_signed(changed.as_bytes(), SIGNATURE, KEY).is_err());
        assert!(read_signed(MANIFEST.as_bytes(), SIGNATURE, OTHER_KEY).is_err());
        assert!(read_signed(MANIFEST.as_bytes(), OTHER_USE, KEY).is_err());
        assert!(read_signed(MANIFEST.as_bytes(), "", KEY).is_err());
        assert!(read_signed(MANIFEST.as_bytes(), SIGNATURE, "").is_err());
    }

    #[test]
    fn only_the_published_file_is_used() {
        let release = read_signed(MANIFEST.as_bytes(), SIGNATURE, KEY).unwrap();
        assert!(matches(b"hello", &release));
        assert!(!matches(b"hellp", &release) && !matches(b"hello!", &release) && !matches(b"", &release));
    }
}
