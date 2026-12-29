//! Everything the user can change, stored as one TOML file.
use crate::layout::{Layout, NodeId};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use std::path::{Path, PathBuf};

pub const DEFAULT_PORT: u16 = 47810;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Modifier {
    None,
    Ctrl,
    Alt,
    Shift,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Switching {
    pub at_edges: bool,
    /// How long to push against an edge before switching.
    pub edge_delay_ms: u32,
    /// Key that must be held to switch at an edge.
    pub modifier: Modifier,
    pub skip_corners: bool,
    pub skip_fullscreen: bool,
    pub wrap_around: bool,
    pub hotkeys: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Control {
    pub pointer_speed: f32,
    pub scroll_speed: f32,
    pub invert_scroll: bool,
    /// Darken this computer's screens while another one is being controlled.
    pub dim: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Exchange {
    pub clipboard: bool,
    pub files: bool,
    pub max_megabytes: u32,
}

/// A phone whose owner has allowed the computers of the group to open it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownPhone {
    #[serde(with = "hexadecimal")]
    pub id: NodeId,
    pub name: String,
    /// Where it was the last time.
    pub address: IpAddr,
    pub port: u16,
}

/// Phones use all 64 bits, and TOML integers are signed.
mod hexadecimal {
    use serde::{de::Error, Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(id: &u64, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format!("{id:016x}"))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
        u64::from_str_radix(&String::deserialize(deserializer)?, 16).map_err(D::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub id: NodeId,
    pub name: String,
    pub group_key: GroupKey,
    pub port: u16,
    /// Computers to connect to directly, for networks that block discovery.
    pub addresses: Vec<String>,
    pub theme: Theme,
    /// Look for devices without Parapar on the local network as well.
    pub find_devices: bool,
    /// Ask GitHub now and then whether there is a newer version.
    pub find_updates: bool,
    /// Install it as well, while nobody uses this computer.
    pub install_updates: bool,
    /// Offer to install a copy that runs from a download folder.
    pub offer_install: bool,
    /// Other computers of the group may use this one as a monitor.
    pub accept_screens: bool,
    /// Phones of the group may see and control this computer.
    pub accept_phones: bool,
    /// Phones that can be opened from here.
    pub phones: Vec<KnownPhone>,
    pub switching: Switching,
    pub control: Control,
    pub exchange: Exchange,
    pub layout: Layout,
    /// Others on the network may ask to see and control this computer.
    pub accept_remote: bool,
    /// Teammates on other networks can reach this computer, with the help of
    /// public relay servers.
    pub internet: bool,
    /// The secret behind the internet address of this computer.
    pub internet_key: GroupKey,
    /// Computers that have proved with a code who they are.
    pub teammates: Vec<Teammate>,
}

/// Allows nothing by itself: the person at the computer is asked, unless they
/// have turned that off for this teammate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Teammate {
    pub id: NodeId,
    pub name: String,
    /// Known to these two computers only.
    pub key: GroupKey,
    /// Where it was last, for networks that block discovery.
    pub address: Option<String>,
    /// The same for other networks.
    #[serde(default)]
    pub internet: Option<String>,
    /// Lets them in without asking. The value says whether they may use the
    /// mouse and keyboard, or only watch.
    #[serde(default)]
    pub always: Option<bool>,
}

impl Default for Switching {
    fn default() -> Self {
        Self {
            at_edges: true,
            edge_delay_ms: 0,
            modifier: Modifier::None,
            skip_corners: true,
            skip_fullscreen: true,
            wrap_around: false,
            hotkeys: true,
        }
    }
}

impl Default for Control {
    fn default() -> Self {
        Self { pointer_speed: 1.0, scroll_speed: 1.0, invert_scroll: false, dim: false }
    }
}

impl Default for Exchange {
    fn default() -> Self {
        Self { clipboard: true, files: true, max_megabytes: 200 }
    }
}

impl Default for Settings {
    fn default() -> Self {
        let name = hostname::get().map_or_else(|_| "My computer".into(), |n| n.to_string_lossy().into_owned());
        Self {
            // TOML integers are signed.
            id: u64::from_le_bytes(random()) >> 1,
            name,
            group_key: GroupKey(random()),
            port: DEFAULT_PORT,
            addresses: Vec::new(),
            theme: Theme::System,
            find_devices: true,
            find_updates: true,
            install_updates: true,
            offer_install: true,
            accept_screens: true,
            accept_phones: true,
            phones: Vec::new(),
            switching: Switching::default(),
            control: Control::default(),
            exchange: Exchange::default(),
            layout: Layout::default(),
            accept_remote: true,
            internet: false,
            internet_key: GroupKey(random()),
            teammates: Vec::new(),
        }
    }
}

impl Settings {
    pub fn default_folder() -> Result<PathBuf> {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .context("neither APPDATA nor HOME is set")?;
        Ok(base.join("Parapar"))
    }

    /// Loads the file, or starts fresh. A damaged file is kept beside it.
    pub fn load(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else { return Self::default() };
        toml::from_str(&text).map(Self::sanitised).unwrap_or_else(|_| {
            let _ = std::fs::rename(path, path.with_extension("damaged.toml"));
            Self::default()
        })
    }

    fn sanitised(mut self) -> Self {
        let speed = |v: f32| if v.is_finite() { v.clamp(0.25, 4.0) } else { 1.0 };
        self.control.pointer_speed = speed(self.control.pointer_speed);
        self.control.scroll_speed = speed(self.control.scroll_speed);
        if !self.layout.is_valid() {
            self.layout = Layout::default();
        }
        self
    }

    /// Writes a new file and swaps it in, so a crash cannot leave half a file.
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let temporary = path.with_extension("new");
        std::fs::write(&temporary, toml::to_string_pretty(self)?)?;
        Ok(std::fs::rename(&temporary, path)?)
    }

    pub fn max_bytes(&self) -> u64 {
        u64::from(self.exchange.max_megabytes) * 1024 * 1024
    }
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).expect("the system has no random source");
    bytes
}

/// Secret shared by all paired computers. Whoever has it can control them.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct GroupKey(pub [u8; 32]);

impl TryFrom<String> for GroupKey {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        const ERROR: &str = "a group key has 64 hexadecimal digits";
        if text.len() != 64 || !text.is_ascii() {
            return Err(ERROR);
        }
        let mut key = [0u8; 32];
        for (i, byte) in key.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).map_err(|_| ERROR)?;
        }
        Ok(Self(key))
    }
}

impl From<GroupKey> for String {
    fn from(key: GroupKey) -> String {
        key.0.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

/// Keeps the secret out of logs and error messages.
impl std::fmt::Debug for GroupKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GroupKey(hidden)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Rect, Screen};

    #[test]
    fn settings_round_trip_and_damage_is_survived() {
        let folder = std::env::temp_dir().join(format!("parapar-settings-{}", std::process::id()));
        let path = folder.join("settings.toml");
        let mut settings = Settings::default();
        let monitor = Rect { left: -10, top: 0, right: 100, bottom: 100 };
        settings.layout.upsert(settings.id, "pc", &Screen { monitors: vec![monitor] });
        let teammate = Teammate { id: 7, name: "mate".into(), key: GroupKey([9; 32]), address: None, internet: None, always: Some(true) };
        let address = IpAddr::from([192, 168, 0, 7]);
        settings.phones.push(KnownPhone { id: u64::MAX - 1, name: "Pixel".into(), address, port: 47811 });
        settings.teammates.push(teammate);
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);

        std::fs::write(&path, "name = [").unwrap();
        assert_ne!(Settings::load(&path).id, settings.id);
        assert!(folder.join("settings.damaged.toml").exists());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
