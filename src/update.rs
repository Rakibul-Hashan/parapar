//! Finds a newer release, checks who made it and replaces the program.
//! Reading from the internet is left to the caller, so all of this can be tested.
//!
//! Every release has a list of its files, signed with a secret key that only the
//! build on GitHub knows. The public half is in the program. Whoever gets into the
//! GitHub account or the connection can therefore not install anything here.
use anyhow::{bail, ensure, Context, Result};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fmt;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::str::FromStr;

/// Where the releases are. Builds for tests may set another address; it cannot
/// be changed in a finished program.
pub const RELEASES: &str = match option_env!("PARAPAR_RELEASES") {
    Some(address) => address,
    None => "https://github.com/Rakibul-Hashan/parapar/releases",
};
const LIST: &str = "Parapar-Update.txt";
/// Belongs to the secret UPDATE_SIGNING_KEY on GitHub. With another key here,
/// installed programs refuse every later release.
const PUBLIC_KEY: &str = include_str!("../assets/update-key.txt");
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
    /// The signed list of the newest release that is neither a draft nor a preview.
    pub fn list_address() -> String {
        format!("{RELEASES}/latest/download/{LIST}")
    }

    /// Where a person can download everything.
    pub fn page() -> String {
        format!("{RELEASES}/latest")
    }

    /// Reads the list, if it was signed with the key of Parapar.
    pub fn read(list: &[u8]) -> Result<Self> {
        Self::read_with(list, PUBLIC_KEY)
    }

    /// The first line is the signature of everything after it.
    fn read_with(list: &[u8], key: &str) -> Result<Self> {
        #[derive(Deserialize)]
        struct List {
            version: String,
            files: Vec<File>,
        }
        #[derive(Deserialize)]
        struct File {
            name: String,
            size: u64,
            sha256: String,
        }
        let key = VerifyingKey::from_bytes(&bytes(key.trim())?)?;
        let end = list.iter().position(|&byte| byte == b'\n').context("The list of the new version is damaged")?;
        let (signature, content) = (&list[..end], &list[end + 1..]);
        let signature = std::str::from_utf8(signature).map_err(anyhow::Error::from).and_then(bytes);
        let is_genuine = signature.is_ok_and(|bytes| key.verify_strict(content, &Signature::from_bytes(&bytes)).is_ok());
        ensure!(is_genuine, "The new version is not signed by the maker of Parapar, so it was not installed.");

        let list: List = serde_json::from_slice(content).context("The list of the new version cannot be read")?;
        let version: Version = list.version.parse()?;
        let file = list.files.into_iter().find(|file| file.name == ARCHIVE);
        let file = file.with_context(|| format!("Version {version} has no {ARCHIVE}"))?;
        ensure!(file.size <= MAX_BYTES, "{ARCHIVE} is too large");
        let address = format!("{RELEASES}/download/v{version}/{ARCHIVE}");
        Ok(Self { version, address, size: file.size, sha256: file.sha256 })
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

/// Reads hexadecimal digits.
fn bytes<const N: usize>(text: &str) -> Result<[u8; N]> {
    ensure!(text.len() == N * 2 && text.bytes().all(|digit| digit.is_ascii_hexdigit()), "This needs {} hexadecimal digits", N * 2);
    let mut bytes = [0; N];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16)?;
    }
    Ok(bytes)
}

fn beside(program: &Path, extension: &str) -> PathBuf {
    program.with_extension(format!("{extension}.exe"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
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

    fn hexadecimal(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// A key only for these tests.
    fn signer() -> SigningKey {
        SigningKey::from_bytes(&[7; 32])
    }

    fn public_key() -> String {
        hexadecimal(signer().verifying_key().as_bytes())
    }

    fn sign(content: &str) -> Vec<u8> {
        let signature = signer().sign(content.as_bytes()).to_bytes();
        format!("{}\n{content}", hexadecimal(&signature)).into_bytes()
    }

    fn list(archive: &[u8]) -> Vec<u8> {
        sign(&format!(
            r#"{{"version": "9.0.0", "other": 1, "files": [
                {{"name": "Parapar-Android.apk", "version": "8.0.0", "size": 1, "sha256": "00"}},
                {{"name": "Parapar-Windows.zip", "version": "9.0.0", "size": {}, "sha256": "{}"}}
            ]}}"#,
            archive.len(),
            hexadecimal(&Sha256::digest(archive))
        ))
    }

    fn release(archive: &[u8]) -> Release {
        Release::read_with(&list(archive), &public_key()).unwrap()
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
        assert_eq!(release.version, Version(9, 0, 0));
        assert!(release.address.ends_with("/releases/download/v9.0.0/Parapar-Windows.zip"), "{}", release.address);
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
    fn only_lists_signed_with_the_right_key_are_read() {
        let list = list(b"archive");
        assert!(Release::read_with(&list, &public_key()).is_ok());
        // The key in the program is another one.
        assert!(Release::read(&list).is_err());
        for position in [0, 64, 130, list.len() - 1] {
            let mut changed = list.clone();
            changed[position] ^= 1;
            assert!(Release::read_with(&changed, &public_key()).is_err(), "{position}");
        }
        let unsigned = &list[129..];
        for wrong in [&list[..128], unsigned, &[b"\n", unsigned].concat(), "é\n{}".as_bytes(), b""] {
            assert!(Release::read_with(wrong, &public_key()).is_err());
        }
    }

    #[test]
    fn a_signed_list_without_the_windows_app_is_refused() {
        for content in [r#"{"version": "9.0.0", "files": []}"#, r#"{"version": "9", "files": []}"#, "text"] {
            assert!(Release::read_with(&sign(content), &public_key()).is_err());
        }
    }

    #[test]
    fn the_key_in_the_program_is_usable() {
        assert!(VerifyingKey::from_bytes(&bytes(PUBLIC_KEY.trim()).unwrap()).is_ok());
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
