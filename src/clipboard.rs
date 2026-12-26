//! Sharing clipboard content: detecting changes, sending and receiving.
use crate::net::Outbox;
use crate::platform::Platform;
use crate::protocol::{ClipKind, Message};
use crate::settings::random;
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Small enough that a mouse event never waits behind much clipboard data.
const CHUNK: usize = 16 * 1024;
const MAX_FILES: usize = 20_000;
const MAX_DEPTH: usize = 32;
/// Received files stay until this many newer transfers have arrived, because
/// the user may still be pasting from an older one.
const KEEP_TRANSFERS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    /// UTF-16, as Windows stores it.
    Text,
    Html,
    RichText,
    /// Device-independent bitmap.
    Image,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    Formats(Vec<(Format, Vec<u8>)>),
    Files(Vec<PathBuf>),
}

/// Detects local clipboard changes, ignoring content that came from the network.
pub struct Watcher {
    state: Mutex<(u32, Option<Content>)>,
}

impl Watcher {
    /// Content already on the clipboard is not shared until it changes.
    pub fn new(platform: &dyn Platform) -> Self {
        Self { state: Mutex::new((platform.clipboard_version(), None)) }
    }

    pub fn poll(&self, platform: &dyn Platform) -> Option<Content> {
        let mut state = self.state.lock().unwrap();
        let version = platform.clipboard_version();
        if version == state.0 {
            return None;
        }
        state.0 = version;
        let content = platform.read_clipboard()?;
        if state.1.as_ref() == Some(&content) {
            return None;
        }
        state.1 = None;
        Some(content)
    }

    pub fn apply(&self, platform: &dyn Platform, content: &Content) {
        let mut state = self.state.lock().unwrap();
        platform.write_clipboard(content);
        // Read back, because the system may convert formats while storing them.
        *state = (platform.clipboard_version(), platform.read_clipboard());
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

/// Content that is ready to send.
pub struct Prepared {
    kind: ClipKind,
    total: u64,
    data: Vec<u8>,
    files: Vec<Entry>,
}

struct Entry {
    source: PathBuf,
    /// Relative path with forward slashes.
    path: String,
    folder: bool,
}

impl Prepared {
    /// Fails if the content is larger than `limit` bytes.
    pub fn new(content: &Content, limit: u64) -> Result<Self> {
        match content {
            Content::Formats(formats) => {
                let size: usize = formats.iter().map(|(_, data)| data.len()).sum();
                ensure!(size as u64 <= limit, "larger than the size limit");
                let data = lz4_flex::compress_prepend_size(&postcard::to_stdvec(formats)?);
                Ok(Self { kind: ClipKind::Formats, total: data.len() as u64, data, files: Vec::new() })
            }
            Content::Files(paths) => {
                let mut prepared = Self { kind: ClipKind::Files, total: 0, data: Vec::new(), files: Vec::new() };
                for path in paths {
                    let name = path.file_name().context("a drive cannot be copied")?;
                    prepared.add(path, name.to_string_lossy().into_owned(), limit, 0)?;
                }
                Ok(prepared)
            }
        }
    }

    fn add(&mut self, source: &Path, path: String, limit: u64, depth: usize) -> Result<()> {
        let info = std::fs::symlink_metadata(source)?;
        // Following links could leave the folder, or loop forever.
        if info.is_symlink() {
            return Ok(());
        }
        ensure!(self.files.len() < MAX_FILES && depth < MAX_DEPTH, "too many files");
        self.files.push(Entry { source: source.to_owned(), path: path.clone(), folder: info.is_dir() });
        if info.is_dir() {
            for entry in std::fs::read_dir(source)? {
                let entry = entry?;
                let child = format!("{path}/{}", entry.file_name().to_string_lossy());
                self.add(&entry.path(), child, limit, depth + 1)?;
            }
        } else {
            self.total += info.len();
            ensure!(self.total <= limit, "larger than the size limit");
        }
        Ok(())
    }

    /// Sends everything, waiting for the network as needed. Stops early, without
    /// an error, if a newer transfer starts or the connection closes.
    pub fn send(&self, outbox: &Outbox, progress: impl FnMut(Progress)) -> Result<()> {
        let transfer = outbox.start_bulk();
        let result = self.send_parts(outbox, transfer, progress);
        if result.is_err() {
            // An empty transfer makes the other side drop the unfinished one.
            outbox.send_bulk(transfer, Message::ClipStart { kind: ClipKind::Formats, total: 0 });
        }
        result
    }

    fn send_parts(&self, outbox: &Outbox, transfer: u64, mut progress: impl FnMut(Progress)) -> Result<()> {
        let send = |message| outbox.send_bulk(transfer, message);
        if !send(Message::ClipStart { kind: self.kind, total: self.total }) {
            return Ok(());
        }
        let mut done = 0;
        for chunk in self.data.chunks(CHUNK) {
            if !send(Message::ClipData(chunk.to_vec())) {
                return Ok(());
            }
            done += chunk.len() as u64;
            progress(Progress { done, total: self.total });
        }
        for entry in &self.files {
            if !send(Message::ClipFile { path: entry.path.clone(), folder: entry.folder }) {
                return Ok(());
            }
            if entry.folder {
                continue;
            }
            let mut file = File::open(&entry.source)?;
            loop {
                let mut chunk = vec![0; CHUNK];
                let n = file.read(&mut chunk)?;
                if n == 0 {
                    break;
                }
                chunk.truncate(n);
                if !send(Message::ClipData(chunk)) {
                    return Ok(());
                }
                done += n as u64;
                progress(Progress { done, total: self.total });
            }
        }
        send(Message::ClipEnd);
        Ok(())
    }
}

/// Rebuilds content on the receiving side. Everything it is given comes from
/// the network, so sizes and paths are checked.
pub struct Assembler {
    root: PathBuf,
    limit: u64,
    current: Option<Incoming>,
}

struct Incoming {
    kind: ClipKind,
    total: u64,
    done: u64,
    data: Vec<u8>,
    folder: PathBuf,
    file: Option<File>,
    top_level: Vec<PathBuf>,
    count: usize,
}

impl Assembler {
    pub fn new(root: PathBuf, limit: u64) -> Self {
        Self { root, limit, current: None }
    }

    pub fn progress(&self) -> Option<Progress> {
        self.current.as_ref().map(|c| Progress { done: c.done, total: c.total })
    }

    /// Returns the content once it is complete. After an error the rest of
    /// that transfer is ignored.
    pub fn push(&mut self, message: Message) -> Result<Option<Content>> {
        let result = self.accept(message);
        if result.is_err() {
            self.current = None;
        }
        result
    }

    fn accept(&mut self, message: Message) -> Result<Option<Content>> {
        if let Message::ClipStart { kind, total } = message {
            self.current = None;
            ensure!(total <= self.limit, "larger than this computer's size limit");
            let folder = self.root.join(format!("{:016x}", u64::from_le_bytes(random())));
            if kind == ClipKind::Files {
                std::fs::create_dir_all(&folder)?;
            }
            self.current = Some(Incoming {
                kind,
                total,
                done: 0,
                data: Vec::new(),
                folder,
                file: None,
                top_level: Vec::new(),
                count: 0,
            });
            return Ok(None);
        }
        let Some(current) = &mut self.current else { return Ok(None) };
        match message {
            Message::ClipFile { path, folder } if current.kind == ClipKind::Files => {
                current.count += 1;
                ensure!(current.count <= MAX_FILES, "too many files");
                let target = current.folder.join(safe_path(&path)?);
                if !path.contains('/') {
                    current.top_level.push(target.clone());
                }
                current.file = None;
                if folder {
                    std::fs::create_dir(&target)?;
                } else {
                    current.file = Some(File::create_new(&target)?);
                }
            }
            Message::ClipData(data) => {
                current.done += data.len() as u64;
                ensure!(current.done <= self.limit, "larger than this computer's size limit");
                match (&mut current.file, current.kind) {
                    (Some(file), _) => file.write_all(&data)?,
                    (None, ClipKind::Formats) => current.data.extend(data),
                    (None, ClipKind::Files) => bail!("data without a file"),
                }
            }
            Message::ClipEnd => {
                let finished = self.current.take().expect("checked above");
                return match finished.kind {
                    ClipKind::Formats => Ok(Some(Content::Formats(decompress(&finished.data, self.limit)?))),
                    ClipKind::Files => {
                        remove_old_transfers(&self.root);
                        Ok((!finished.top_level.is_empty()).then_some(Content::Files(finished.top_level)))
                    }
                };
            }
            _ => bail!("unexpected clipboard message"),
        }
        Ok(None)
    }
}

fn decompress(data: &[u8], limit: u64) -> Result<Vec<(Format, Vec<u8>)>> {
    // The size comes first; check it before memory is reserved for it.
    let size = data.first_chunk::<4>().context("clipboard data is too short")?;
    ensure!(u64::from(u32::from_le_bytes(*size)) <= limit + 1024, "larger than this computer's size limit");
    Ok(postcard::from_bytes(&lz4_flex::decompress_size_prepended(data)?)?)
}

/// Accepts only plain relative paths, so files cannot be written elsewhere.
fn safe_path(path: &str) -> Result<PathBuf> {
    let parts: Vec<&str> = path.split('/').collect();
    ensure!(parts.len() <= MAX_DEPTH, "path is too deep");
    for part in &parts {
        let stem = part.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
        let is_device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (stem.chars().count() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")));
        let is_plain = !part.is_empty()
            && part.len() <= 255
            && !part.ends_with(['.', ' '])
            && !part.chars().any(|c| c.is_control() || r#"<>:"\|?*"#.contains(c));
        ensure!(is_plain && !is_device, "a file name is not allowed here: {part:?}");
    }
    Ok(parts.iter().collect())
}

fn remove_old_transfers(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root) else { return };
    let mut folders: Vec<_> = entries
        .flatten()
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    folders.sort();
    let excess = folders.len().saturating_sub(KEEP_TRANSFERS);
    for (_, folder) in folders.drain(..excess) {
        let _ = std::fs::remove_dir_all(folder);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_cannot_leave_the_folder() {
        for bad in ["../a", "a/../../b", "/etc/x", "C:/x", "a\\b", "", "a//b", "NUL", "con.txt", "COM1", "x.", "a:b"] {
            assert!(safe_path(bad).is_err(), "{bad:?}");
        }
        assert_eq!(safe_path("ছবি/a b.txt").unwrap(), Path::new("ছবি").join("a b.txt"));
    }

    #[test]
    fn size_limits_hold_on_both_sides() {
        let big = Content::Formats(vec![(Format::Text, vec![0; 5000])]);
        assert!(Prepared::new(&big, 1000).is_err());
        let mut assembler = Assembler::new(std::env::temp_dir(), 1000);
        assert!(assembler.push(Message::ClipStart { kind: ClipKind::Formats, total: 5000 }).is_err());
        // A lying sender: small total, too much data.
        assembler.push(Message::ClipStart { kind: ClipKind::Formats, total: 10 }).unwrap();
        assert!(assembler.push(Message::ClipData(vec![0; 2000])).is_err());
        // Compressed data that claims to expand to 4 GB.
        assert!(decompress(&[0xFF; 32], 1000).is_err());
    }
}
