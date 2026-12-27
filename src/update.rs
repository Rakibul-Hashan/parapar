//! Finds a newer release on GitHub, checks the download and replaces the program.
//! Reading from the internet is left to the caller, so all of this can be tested.
use anyhow::{bail, ensure, Context, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fmt;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::str::FromStr;

/// The newest release that is neither a draft nor a preview. Builds for tests
/// may set another address; it cannot be changed in a finished program.
pub const SOURCE: &str = match option_env!("PARAPAR_RELEASES") {
    Some(address) => address,
    None => "https://api.github.com/repos/Rakibul-Hashan/parapar/releases/latest",
};
/// Where a person can download everything.
pub const DOWNLOAD_PAGE: &str = "https://github.com/Rakibul-Hashan/parapar/releases/latest";
const ARCHIVE: &str = "Parapar-Windows.zip";
const PROGRAM: &str = "parapar.exe";
/// Far above any real size. Keeps a wrong file from filling the memory.
const MAX_BYTES: u64 = 200 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(u32, u32, u32);

impl Version {
    pub fn current() -> Self {
        env!("CARGO_PKG_VERSION").parse().expect("Cargo.toml has a version with three numbers")
    }
}

impl FromStr for Version {
    type Err = anyhow::Error;

    /// Accepts "1.2.3" and the tag "v1.2.3".
    fn from_str(text: &str) -> Result<Self> {
        let mut numbers = text.strip_prefix('v').unwrap_or(text).split('.').map(str::parse);
        match (numbers.next(), numbers.next(), numbers.next(), numbers.next()) {
            (Some(Ok(major)), Some(Ok(minor)), Some(Ok(patch)), None) => Ok(Self(major, minor, patch)),
            _ => bail!("“{text}” is not a version"),
        }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: Version,
    pub address: String,
    pub size: u64,
    sha256: String,
}

impl Release {
    /// Reads the answer of GitHub.
    pub fn parse(json: &[u8]) -> Result<Self> {
        #[derive(Deserialize)]
        struct Answer {
            tag_name: String,
            assets: Vec<Asset>,
        }
        #[derive(Deserialize)]
        struct Asset {
            name: String,
            size: u64,
            browser_download_url: String,
            digest: Option<String>,
        }
        let answer: Answer = serde_json::from_slice(json).context("GitHub sent an unexpected answer")?;
        let version = answer.tag_name.parse()?;
        let asset = answer.assets.into_iter().find(|asset| asset.name == ARCHIVE);
        let asset = asset.with_context(|| format!("Version {version} has no {ARCHIVE} yet"))?;
        ensure!(asset.size <= MAX_BYTES, "{ARCHIVE} is too large");
        let digest = asset.digest.context("GitHub does not say how to check the download")?;
        let sha256 = digest.strip_prefix("sha256:").context("GitHub uses an unknown kind of check")?.to_lowercase();
        Ok(Self { version, address: asset.browser_download_url, size: asset.size, sha256 })
    }

    /// The new program out of the downloaded archive.
    pub fn unpack(&self, archive: &[u8]) -> Result<Vec<u8>> {
        let found: String = Sha256::digest(archive).iter().map(|byte| format!("{byte:02x}")).collect();
        ensure!(found == self.sha256, "The download is damaged. Try again.");
        let mut archive = zip::ZipArchive::new(Cursor::new(archive)).context("The download cannot be opened")?;
        let is_program = |name: &str| name.rsplit(['/', '\\']).next() == Some(PROGRAM);
        let name = archive.file_names().flatten().find(|name| is_program(name)).map(|name| name.into_owned());
        let file = archive.by_name(&name.with_context(|| format!("The download has no {PROGRAM}"))?)?;
        let mut program = Vec::new();
        file.take(MAX_BYTES).read_to_end(&mut program)?;
        ensure!(program.starts_with(b"MZ"), "The download is not a Windows program");
        Ok(program)
    }
}

/// Puts the new program in the place of the running one, which Windows allows
/// to be renamed but not to be changed. Nothing changes if this fails.
pub fn replace_program(current: &Path, program: &[u8]) -> Result<()> {
    let (new, old) = (beside(current, "new"), beside(current, "old"));
    let explain = || format!("Parapar cannot change files in {}", current.parent().unwrap_or(current).display());
    std::fs::write(&new, program).with_context(explain)?;
    // Left from an earlier update.
    let _ = std::fs::remove_file(&old);
    let result = std::fs::rename(current, &old).and_then(|()| {
        std::fs::rename(&new, current).inspect_err(|_| {
            let _ = std::fs::rename(&old, current);
        })
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    result.with_context(explain)
}

/// Removes the previous version once it no longer runs.
pub fn remove_previous(current: &Path) {
    let _ = std::fs::remove_file(beside(current, "old"));
}

fn beside(program: &Path, extension: &str) -> PathBuf {
    program.with_extension(format!("{extension}.exe"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn archive(name: &str, content: &[u8]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in [("parapar-9.0.0/README.md", &b"text"[..]), (name, content)] {
            writer.start_file(name, SimpleFileOptions::default()).unwrap();
            writer.write_all(content).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    fn release(archive: &[u8]) -> Release {
        let digest: String = Sha256::digest(archive).iter().map(|byte| format!("{byte:02X}")).collect();
        let json = format!(
            r#"{{"tag_name": "v9.0.0", "other": 1, "assets": [
                {{"name": "Parapar-Android.apk", "size": 1, "browser_download_url": "https://a", "digest": null}},
                {{"name": "Parapar-Windows.zip", "size": {}, "browser_download_url": "https://b", "digest": "sha256:{digest}"}}
            ]}}"#,
            archive.len()
        );
        Release::parse(json.as_bytes()).unwrap()
    }

    #[test]
    fn versions_are_compared_by_number() {
        let version = |text: &str| text.parse::<Version>().unwrap();
        assert!(version("v0.10.0") > version("0.9.12"));
        assert!(version("1.0.0") > version("0.99.99"));
        assert_eq!(version("v0.6.0").to_string(), "0.6.0");
        for wrong in ["", "v1.2", "1.2.3.4", "1.2.x", "1.2.3-beta"] {
            assert!(wrong.parse::<Version>().is_err(), "{wrong}");
        }
    }

    #[test]
    fn the_program_is_taken_out_of_the_archive() {
        let archive = archive("parapar-9.0.0/parapar.exe", b"MZ new");
        let release = release(&archive);
        assert_eq!((release.version, release.address.as_str()), (Version(9, 0, 0), "https://b"));
        assert_eq!(release.unpack(&archive).unwrap(), b"MZ new");
    }

    #[test]
    fn damaged_and_unexpected_downloads_are_refused() {
        let good = archive("parapar.exe", b"MZ new");
        let mut damaged = good.clone();
        damaged[40] ^= 1;
        assert!(release(&good).unpack(&damaged).is_err());
        for wrong in [archive("not-parapar.exe", b"MZ"), archive("parapar.exe", b"text"), b"no archive".to_vec()] {
            assert!(release(&wrong).unpack(&wrong).is_err());
        }
    }

    #[test]
    fn a_release_that_cannot_be_checked_is_refused() {
        let asset = r#"{"name": "Parapar-Windows.zip", "size": 1, "browser_download_url": "https://b", "digest": null}"#;
        for assets in ["", asset] {
            let json = format!(r#"{{"tag_name": "v9.0.0", "assets": [{assets}]}}"#);
            assert!(Release::parse(json.as_bytes()).is_err());
        }
    }

    #[test]
    fn the_running_program_is_replaced_and_the_old_one_removed() {
        let folder = std::env::temp_dir().join(format!("parapar-update-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join("Parapar.exe");
        std::fs::write(&program, "old").unwrap();
        replace_program(&program, b"new").unwrap();
        assert_eq!(std::fs::read(&program).unwrap(), b"new");
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 2);
        remove_previous(&program);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(replace_program(&program, b"new").is_err());
    }
}
