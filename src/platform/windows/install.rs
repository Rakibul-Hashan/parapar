//! Puts Parapar in a fixed place, so that it is downloaded only once.
//!
//! `Parapar-Setup.exe` is the program itself under another name. It copies itself
//! into the folder for programs of this user, which needs no administrator rights,
//! and updates replace it there.
use super::{end_other_copies, set_starts_with_windows, starts_with_windows, wide};
use crate::update::{self, Version};
use anyhow::{ensure, Context, Result};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use windows::core::{Interface, GUID, HSTRING, PCWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_Programs, IShellLinkW, SHGetKnownFolderPath, ShellLink,
    KF_FLAG_DEFAULT,
};
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

pub const UNINSTALL_OPTION: &str = "--uninstall";
/// Where Windows keeps its list of installed programs.
const LIST_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Parapar";
const SHORTCUT: &str = "Parapar.lnk";

fn known_folder(id: &GUID) -> Result<PathBuf> {
    // SAFETY: Windows allocates the text, which is copied before it is freed.
    unsafe {
        let text = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)?;
        let path = text.to_string();
        CoTaskMemFree(Some(text.0 as *const _));
        Ok(path?.into())
    }
}

/// Where Parapar is, or would be, installed.
pub fn program() -> Result<PathBuf> {
    Ok(known_folder(&FOLDERID_LocalAppData)?.join("Programs").join("Parapar").join("parapar.exe"))
}

/// Whether this is the installed copy, and not one in a download folder.
pub fn is_installed() -> bool {
    let real = |path: PathBuf| path.canonicalize().ok();
    let own = std::env::current_exe().ok().and_then(real);
    own.is_some() && own == program().ok().and_then(real)
}

/// The download has this name, possibly with a number that the browser added.
pub fn is_setup() -> bool {
    let name = std::env::current_exe().ok().and_then(|path| Some(path.file_stem()?.to_string_lossy().to_lowercase()));
    name.is_some_and(|name| name.starts_with("parapar-setup"))
}

/// Installs this copy and starts it from its new place.
pub fn run_setup() -> Result<()> {
    end_other_copies().context("Close Parapar with a right click on its symbol beside the clock, then try again")?;
    install()?;
    super::start_program(&program()?, false, "")
}

/// Copies this program to its place. A newer version there stays.
pub fn install() -> Result<()> {
    let program = program()?;
    if installed_version().is_none_or(|installed| installed <= Version::current()) || !program.exists() {
        let folder = program.parent().context("no folder for programs")?;
        std::fs::create_dir_all(folder).with_context(|| format!("Parapar cannot create {}", folder.display()))?;
        let content = std::fs::read(std::env::current_exe()?)?;
        if program.exists() {
            update::replace_program(&program, &content)?;
        } else {
            std::fs::write(&program, content).with_context(|| format!("Parapar cannot write {}", program.display()))?;
        }
        register(&program)?;
    }
    for folder in [&FOLDERID_Programs, &FOLDERID_Desktop] {
        create_shortcut(&program, &known_folder(folder)?.join(SHORTCUT))?;
    }
    if starts_with_windows() {
        set_starts_with_windows(Some(&program))?;
    }
    Ok(())
}

/// An update changes the version that Windows shows in its list.
pub fn refresh() {
    if is_installed() {
        let _ = program().and_then(|program| register(&program));
    }
}

/// Asked for by Windows, from its list of programs.
pub fn uninstall() -> Result<()> {
    ensure!(is_installed(), "This copy of Parapar is not installed. Delete its file instead.");
    if !super::ask("Remove Parapar from this PC?\n\nYour settings stay, in case you install it again.") {
        return Ok(());
    }
    end_other_copies().context("Close Parapar with a right click on its symbol beside the clock, then try again")?;
    let program = program()?;
    for folder in [&FOLDERID_Programs, &FOLDERID_Desktop] {
        let _ = std::fs::remove_file(known_folder(folder)?.join(SHORTCUT));
    }
    if starts_with_windows() {
        set_starts_with_windows(None)?;
    }
    // SAFETY: the text ends with zero.
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(LIST_KEY).as_ptr()) };
    // A program cannot delete itself while it runs, so this waits a moment.
    let folder = program.parent().context("no folder for programs")?;
    let command = format!(
        r#"/d /c "ping -n 4 127.0.0.1 >nul & del /q "{0}\parapar.exe" "{0}\parapar.old.exe" "{0}\parapar.new.exe" & rmdir "{0}"""#,
        folder.display()
    );
    std::process::Command::new("cmd.exe")
        .raw_arg(command)
        .current_dir(std::env::temp_dir())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    Ok(())
}

fn create_shortcut(program: &Path, shortcut: &Path) -> Result<()> {
    // SAFETY: plain calls on objects that live until the end of the block.
    unsafe {
        // Fails if this thread uses COM in another way already, which works as well.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let program = HSTRING::from(program);
        link.SetPath(&program)?;
        link.SetIconLocation(&program, 0)?;
        link.SetDescription(&HSTRING::from("One mouse and keyboard for all your PCs"))?;
        let file: IPersistFile = link.cast()?;
        let path = HSTRING::from(shortcut);
        file.Save(PCWSTR(path.as_ptr()), true).with_context(|| format!("{} was not created", shortcut.display()))
    }
}

fn register(program: &Path) -> Result<()> {
    let folder = program.parent().context("no folder for programs")?;
    let texts = [
        ("DisplayName", "Parapar".to_owned()),
        ("DisplayVersion", Version::current().to_string()),
        ("DisplayIcon", program.display().to_string()),
        ("Publisher", "Rakibul Hashan Rabbi".to_owned()),
        ("InstallLocation", folder.display().to_string()),
        ("UninstallString", format!("\"{}\" {UNINSTALL_OPTION}", program.display())),
        ("URLInfoAbout", "https://github.com/Rakibul-Hashan/parapar".to_owned()),
    ];
    for (name, text) in texts {
        let text = wide(&text);
        set_value(name, REG_SZ, text.as_ptr().cast(), text.len() * 2)?;
    }
    for name in ["NoModify", "NoRepair"] {
        set_value(name, REG_DWORD, (&raw const YES).cast(), size_of::<u32>())?;
    }
    Ok(())
}

static YES: u32 = 1;

fn set_value(name: &str, kind: u32, data: *const std::ffi::c_void, size: usize) -> Result<()> {
    // SAFETY: `data` points to `size` bytes that outlive the call.
    let status = unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, wide(LIST_KEY).as_ptr(), wide(name).as_ptr(), kind, data, size as u32)
    };
    ensure!(status == ERROR_SUCCESS, "Windows refused to list Parapar as a program (error {status})");
    Ok(())
}

fn installed_version() -> Option<Version> {
    let mut text = [0u16; 32];
    let mut size = size_of_val(&text) as u32;
    // SAFETY: `size` is the size of the buffer.
    let status = unsafe {
        let (key, name) = (wide(LIST_KEY), wide("DisplayVersion"));
        let kind = null_mut();
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, kind, text.as_mut_ptr().cast(), &mut size)
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let end = text.iter().position(|&unit| unit == 0)?;
    String::from_utf16(&text[..end]).ok()?.parse().ok()
}
