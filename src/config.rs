//! Settings file and pairing code.
use crate::geometry::Side;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub const DEFAULT_PORT: u16 = 47810;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Has the physical mouse and keyboard.
    Host,
    /// Is controlled by the host.
    Peer,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub role: Role,
    pub name: String,
    pub pairing_code: PairingCode,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_true")]
    pub sync_clipboard: bool,
    /// Peer only: where this computer sits, seen from the host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<Side>,
    /// Peer only: the host's IP address. Found automatically when missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_address: Option<String>,
}

fn default_port() -> u16 {
    DEFAULT_PORT
}
fn default_true() -> bool {
    true
}

impl Config {
    pub fn default_path() -> Result<PathBuf> {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .context("neither APPDATA nor HOME is set")?;
        Ok(base.join("Parapar").join("config.toml"))
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read {}", path.display()))?;
        let config: Config =
            toml::from_str(&text).with_context(|| format!("invalid settings in {}", path.display()))?;
        if config.role == Role::Peer && config.side.is_none() {
            bail!("`side` is required when role is \"peer\"");
        }
        Ok(config)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, toml::to_string_pretty(self)?)
            .with_context(|| format!("cannot write {}", path.display()))
    }
}

/// A random 100-bit secret shared by paired computers. It is generated rather
/// than chosen, so a recorded handshake cannot be broken by guessing passwords.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PairingCode(String);

impl PairingCode {
    /// Crockford base32: no I, L, O or U, which are easily misread.
    const ALPHABET: &'static [u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    const LENGTH: usize = 20;

    pub fn generate() -> Result<Self> {
        let mut bytes = [0u8; Self::LENGTH];
        getrandom::fill(&mut bytes).context("no system random source")?;
        // 256 is a multiple of 32, so the remainder is unbiased.
        Ok(Self(bytes.iter().map(|b| Self::ALPHABET[usize::from(b % 32)] as char).collect()))
    }

    pub fn key(&self) -> [u8; 32] {
        Sha256::new().chain_update(b"parapar pairing v1").chain_update(&self.0).finalize().into()
    }
}

impl TryFrom<String> for PairingCode {
    type Error = anyhow::Error;

    fn try_from(text: String) -> Result<Self> {
        let code: String = text
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .map(|c| match c.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                other => other,
            })
            .collect();
        if code.len() != Self::LENGTH || !code.bytes().all(|b| Self::ALPHABET.contains(&b)) {
            bail!("a pairing code has {} letters and digits", Self::LENGTH);
        }
        Ok(Self(code))
    }
}

impl From<PairingCode> for String {
    fn from(code: PairingCode) -> String {
        code.to_string()
    }
}

impl std::fmt::Display for PairingCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (i, c) in self.0.chars().enumerate() {
            if i > 0 && i % 4 == 0 {
                f.write_str("-")?;
            }
            write!(f, "{c}")?;
        }
        Ok(())
    }
}

/// Keeps the secret out of logs and error messages.
impl std::fmt::Debug for PairingCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PairingCode(hidden)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_code_survives_sloppy_typing() {
        let code = PairingCode::generate().unwrap();
        let typed = format!(" {} ", code.to_string().to_lowercase().replace('0', "o"));
        assert!(PairingCode::try_from(typed).unwrap() == code);
        assert!(PairingCode::try_from("short".to_string()).is_err());
    }

    #[test]
    fn settings_round_trip() {
        let config = Config {
            role: Role::Peer,
            name: "laptop".into(),
            pairing_code: PairingCode::generate().unwrap(),
            port: DEFAULT_PORT,
            sync_clipboard: true,
            side: Some(Side::Right),
            host_address: None,
        };
        let path = std::env::temp_dir().join(format!("parapar-test-{}.toml", std::process::id()));
        config.save(&path).unwrap();
        let loaded = Config::load(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(loaded.pairing_code == config.pairing_code);
        assert_eq!(loaded.side, Some(Side::Right));
    }
}
