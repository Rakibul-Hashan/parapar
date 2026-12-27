//! Additional monitors that exist only in software.
//!
//! Windows needs a driver for them. Parapar carries the signed release of the
//! open source Virtual Display Driver (see `assets/display-driver`), which
//! runs outside the kernel. The driver offers a fixed number of monitors that
//! stay disconnected from the desktop until they are used.
use super::*;
use crate::platform::ExtraMonitors;
use std::path::Path;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::System::SystemInformation::IMAGE_FILE_MACHINE_ARM64;

/// Additional monitors that can be in use at the same time.
const MONITORS: usize = 2;
const HARDWARE_ID: &str = r"Root\MttVDD";
const DEVICE_NAME: &str = "Virtual Display Driver";
/// Where the driver looks for the folder with its settings.
const DRIVER_KEY: &str = r"SOFTWARE\MikeTheTech\VirtualDisplayDriver";
const DRIVER_PATH: &str = "VDDPATH";
const CLASS_KEY: &str = r"SYSTEM\CurrentControlSet\Control\Class";
const DISPLAY_CLASS: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0x4d36e968_e325_11ce_bfc1_08002be10318);
const FILES: [(&str, &[u8]); 4] = [
    ("MttVDD.inf", include_bytes!("../../../assets/display-driver/MttVDD.inf")),
    ("mttvdd.cat", include_bytes!("../../../assets/display-driver/mttvdd.cat")),
    ("MttVDD.dll", include_bytes!("../../../assets/display-driver/MttVDD.dll")),
    ("LICENSE.txt", include_bytes!("../../../assets/display-driver/LICENSE.txt")),
];
/// Common sizes of laptop, tablet and desktop screens.
const SIZES: [(u32, u32); 24] = [
    (1024, 768), (1280, 720), (1280, 800), (1280, 1024), (1360, 768), (1366, 768), (1440, 900), (1536, 864),
    (1600, 900), (1680, 1050), (1920, 1080), (1920, 1200), (1920, 1280), (2160, 1440), (2256, 1504), (2400, 1600),
    (2560, 1080), (2560, 1440), (2560, 1600), (2736, 1824), (2880, 1800), (3000, 2000), (3440, 1440), (3840, 2160),
];
/// Windows adds and removes monitors in the background.
const TIMEOUT: Duration = Duration::from_secs(8);

pub const INSTALL_OPTION: &str = "--install-monitor-driver";
pub const REMOVE_OPTION: &str = "--remove-monitor-driver";

/// Names of the additional monitors that Parapar uses at the moment.
static IN_USE: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn is_in_use(name: &str) -> bool {
    IN_USE.lock().unwrap().iter().any(|used| used == name)
}

/// An additional monitor that is part of the desktop until this is dropped.
pub struct ExtraMonitor {
    pub name: String,
}

impl ExtraMonitor {
    pub fn connect(size: (u32, u32), position: Point) -> Result<Self> {
        let monitor = {
            let mut in_use = IN_USE.lock().unwrap();
            let free = virtual_adapters().into_iter().find(|adapter| !in_use.contains(&adapter.name));
            let name = free.context("the driver for additional monitors is not ready")?.name;
            in_use.push(name.clone());
            // From here on, dropping it gives the name back.
            Self { name }
        };
        // Windows may list no modes before the monitor is connected.
        let mode = closest(&modes(&monitor.name), size).unwrap_or(Mode { width: size.0, height: size.1, frequency: 60 });
        set_mode(&monitor.name, Some((mode, position)))?;
        let deadline = std::time::Instant::now() + TIMEOUT;
        while area(&monitor.name).is_none() {
            ensure!(std::time::Instant::now() < deadline, "Windows did not add the monitor");
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(monitor)
    }
}

impl Drop for ExtraMonitor {
    fn drop(&mut self) {
        // Nothing is left to do if this fails; the next start tries again.
        let _ = set_mode(&self.name, None);
        IN_USE.lock().unwrap().retain(|name| *name != self.name);
    }
}

/// Disconnects the additional monitors, including those that an earlier run
/// left behind. With a driver from another program, only the ones in use here.
pub fn disconnect_all() {
    let is_ours = is_ours();
    for adapter in virtual_adapters().iter().filter(|a| a.is_connected && (is_ours || is_in_use(&a.name))) {
        let _ = set_mode(&adapter.name, None);
    }
}

struct Adapter {
    name: String,
    is_connected: bool,
}

fn virtual_adapters() -> Vec<Adapter> {
    adapters().into_iter().filter(|(_, is_virtual)| *is_virtual).map(|(adapter, _)| adapter).collect()
}

/// Every place where Windows can connect a monitor, and whether it is virtual.
fn adapters() -> Vec<(Adapter, bool)> {
    let mut adapters = Vec::new();
    for index in 0.. {
        unsafe {
            let mut device: DISPLAY_DEVICEW = std::mem::zeroed();
            device.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
            if EnumDisplayDevicesW(null(), index, &mut device, 0) == 0 {
                return adapters;
            }
            let is_virtual = from_wide(&device.DeviceID).eq_ignore_ascii_case(HARDWARE_ID)
                || from_wide(&device.DeviceString) == DEVICE_NAME;
            let is_connected = device.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP != 0;
            adapters.push((Adapter { name: from_wide(&device.DeviceName), is_connected }, is_virtual));
        }
    }
    adapters
}

/// Position and size on the desktop, or None if it is not part of it.
pub fn area(name: &str) -> Option<Rect> {
    unsafe {
        let mut mode: DEVMODEW = std::mem::zeroed();
        mode.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        if EnumDisplaySettingsW(wide(name).as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode) == 0 {
            return None;
        }
        let POINTL { x, y } = mode.Anonymous1.Anonymous2.dmPosition;
        let area = Rect { left: x, top: y, right: x + mode.dmPelsWidth as i32, bottom: y + mode.dmPelsHeight as i32 };
        area.is_valid().then_some(area)
    }
}

pub fn main_monitor() -> Option<String> {
    let names = adapters().into_iter().map(|(adapter, _)| adapter).filter(|adapter| adapter.is_connected);
    names.map(|adapter| adapter.name).find(|name| area(name).is_some_and(|area| (area.left, area.top) == (0, 0)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Mode {
    width: u32,
    height: u32,
    frequency: u32,
}

fn modes(name: &str) -> Vec<Mode> {
    let name = wide(name);
    let mut modes = Vec::new();
    for index in 0.. {
        unsafe {
            let mut mode: DEVMODEW = std::mem::zeroed();
            mode.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
            if EnumDisplaySettingsW(name.as_ptr(), index, &mut mode) == 0 {
                break;
            }
            if mode.dmBitsPerPel == 32 {
                let (width, height, frequency) = (mode.dmPelsWidth, mode.dmPelsHeight, mode.dmDisplayFrequency);
                modes.push(Mode { width, height, frequency });
            }
        }
    }
    modes
}

/// The same size if possible, or else the largest one of the same shape that
/// is not larger, or else the largest one that fits.
fn closest(modes: &[Mode], (width, height): (u32, u32)) -> Option<Mode> {
    let rank = |mode: &&Mode| {
        let fits = mode.width <= width && mode.height <= height;
        // Sizes such as 1366 x 768 are only nearly 16:9.
        let difference = (u64::from(mode.width) * u64::from(height)).abs_diff(u64::from(mode.height) * u64::from(width));
        let has_shape = difference * 100 <= u64::from(width) * u64::from(height);
        let area = i64::from(mode.width) * i64::from(mode.height);
        (
            (mode.width, mode.height) == (width, height),
            fits && has_shape,
            fits,
            if fits { area } else { -area },
            // More than 60 pictures per second only cost time.
            std::cmp::Reverse(mode.frequency.abs_diff(60)),
        )
    };
    modes.iter().max_by_key(rank).copied()
}

/// Connects a monitor in this mode, or disconnects it.
fn set_mode(name: &str, wanted: Option<(Mode, Point)>) -> Result<()> {
    unsafe {
        let mut mode: DEVMODEW = std::mem::zeroed();
        mode.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        // A size of zero disconnects it.
        mode.dmFields = DM_POSITION | DM_PELSWIDTH | DM_PELSHEIGHT;
        if let Some((Mode { width, height, frequency }, position)) = wanted {
            mode.dmFields |= DM_DISPLAYFREQUENCY | DM_BITSPERPEL;
            mode.dmPelsWidth = width;
            mode.dmPelsHeight = height;
            mode.dmDisplayFrequency = frequency;
            mode.dmBitsPerPel = 32;
            mode.Anonymous1.Anonymous2.dmPosition = POINTL { x: position.x, y: position.y };
        }
        let flags = CDS_UPDATEREGISTRY | CDS_NORESET;
        let status = ChangeDisplaySettingsExW(wide(name).as_ptr(), &mode, null_mut(), flags, null());
        ensure!(status == DISP_CHANGE_SUCCESSFUL, "Windows refused the monitor (error {status})");
        let status = ChangeDisplaySettingsExW(null(), null(), null_mut(), 0, null());
        ensure!(status == DISP_CHANGE_SUCCESSFUL, "Windows refused the new arrangement (error {status})");
    }
    Ok(())
}

// ----- Driver -----

pub fn status() -> ExtraMonitors {
    match virtual_adapters().len() {
        0 if is_arm() => ExtraMonitors::Unsupported,
        0 => ExtraMonitors::NotInstalled,
        count => ExtraMonitors::Available(count),
    }
}

fn is_arm() -> bool {
    unsafe {
        let (mut process, mut machine) = (0, 0);
        IsWow64Process2(GetCurrentProcess(), &mut process, &mut machine) != 0 && machine == IMAGE_FILE_MACHINE_ARM64
    }
}

/// Only administrators can write here, so other programs cannot change what
/// the driver loads.
fn driver_folder() -> Result<PathBuf> {
    let programs = std::env::var_os("ProgramFiles").context("ProgramFiles is not set")?;
    Ok(PathBuf::from(programs).join(APP_NAME).join("Display driver"))
}

fn machine_text(key: &str, name: &str) -> Option<String> {
    let mut text = [0u16; 512];
    let mut size = std::mem::size_of_val(&text) as u32;
    let status = unsafe {
        let data = text.as_mut_ptr().cast();
        let (key, name) = (wide(key), wide(name));
        RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), data, &mut size)
    };
    (status == ERROR_SUCCESS).then(|| from_wide(&text))
}

/// True if Parapar installed the driver, and not another program.
pub fn is_ours() -> bool {
    machine_text(DRIVER_KEY, DRIVER_PATH).is_some_and(|folder| driver_folder().is_ok_and(|own| own == Path::new(&folder)))
}

/// Asks for administrator rights and waits until the driver is installed or
/// removed. `option` is one of the two options above.
pub fn change_driver(option: &str) -> Result<()> {
    unsafe {
        let (verb, arguments) = (wide("runas"), wide(option));
        let program = wide(&std::env::current_exe()?.display().to_string());
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        info.lpVerb = verb.as_ptr();
        info.lpFile = program.as_ptr();
        info.lpParameters = arguments.as_ptr();
        info.nShow = SW_SHOWNORMAL;
        ensure!(ShellExecuteExW(&mut info) != 0 && !info.hProcess.is_null(), "administrator rights were not given");
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1;
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
        // The other process has shown what went wrong.
        ensure!(code == 0, "the driver was not changed");
    }
    // The monitors appear a moment after the driver.
    let deadline = std::time::Instant::now() + TIMEOUT;
    let is_wanted = option == INSTALL_OPTION;
    while matches!(status(), ExtraMonitors::Available(_)) != is_wanted {
        ensure!(std::time::Instant::now() < deadline, "restart Windows to finish");
        std::thread::sleep(Duration::from_millis(200));
    }
    if is_wanted {
        // Windows extends the desktop to new monitors by itself, one by one.
        for _ in 0..8 {
            std::thread::sleep(Duration::from_millis(500));
            disconnect_all();
        }
    }
    Ok(())
}

/// Runs in the process with administrator rights.
pub fn install_driver() -> Result<()> {
    ensure!(is_elevated(), "administrator rights are needed");
    ensure!(!is_arm(), "there is no driver for computers with an ARM processor");
    ensure!(virtual_adapters().is_empty(), "the driver is installed already");
    if is_ours() {
        // Left over from an attempt that did not finish.
        remove_devices()?;
    }
    let folder = driver_folder()?;
    std::fs::create_dir_all(&folder)?;
    for (name, data) in FILES {
        std::fs::write(folder.join(name), data)?;
    }
    std::fs::write(folder.join("vdd_settings.xml"), driver_settings())?;
    let result = register_folder(&folder).and_then(|()| add_device(&folder.join("MttVDD.inf")));
    if result.is_err() {
        let _ = remove_driver();
    }
    result
}

/// Runs in the process with administrator rights.
pub fn remove_driver() -> Result<()> {
    ensure!(is_elevated(), "administrator rights are needed");
    ensure!(is_ours(), "the driver belongs to another program");
    remove_devices()?;
    unsafe { RegDeleteKeyValueW(HKEY_LOCAL_MACHINE, wide(DRIVER_KEY).as_ptr(), wide(DRIVER_PATH).as_ptr()) };
    std::fs::remove_dir_all(driver_folder()?)?;
    Ok(())
}

fn driver_settings() -> String {
    let sizes: String = SIZES
        .iter()
        .map(|(width, height)| {
            format!(
                "    <resolution><width>{width}</width><height>{height}</height>\
                 <refresh_rate>60</refresh_rate></resolution>\n"
            )
        })
        .collect();
    format!(
        "<?xml version='1.0' encoding='utf-8'?>\n<vdd_settings>\n  <monitors><count>{MONITORS}</count></monitors>\n  \
         <gpu><friendlyname>default</friendlyname></gpu>\n  <resolutions>\n{sizes}  </resolutions>\n  \
         <options><HardwareCursor>true</HardwareCursor><logging>false</logging>\
         <debuglogging>false</debuglogging></options>\n</vdd_settings>\n"
    )
}

fn register_folder(folder: &Path) -> Result<()> {
    let value = wide(&folder.display().to_string());
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_LOCAL_MACHINE,
            wide(DRIVER_KEY).as_ptr(),
            wide(DRIVER_PATH).as_ptr(),
            REG_SZ,
            value.as_ptr().cast(),
            (value.len() * 2) as u32,
        )
    };
    ensure!(status == ERROR_SUCCESS, "the settings of the driver cannot be saved (error {status})");
    Ok(())
}

fn last_error(what: &str) -> anyhow::Error {
    anyhow::anyhow!("{what}: {}", std::io::Error::last_os_error())
}

/// A list of devices that is freed at the end.
struct Devices(HDEVINFO);

impl Drop for Devices {
    fn drop(&mut self) {
        unsafe { SetupDiDestroyDeviceInfoList(self.0) };
    }
}

fn new_device() -> SP_DEVINFO_DATA {
    SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..unsafe { std::mem::zeroed() } }
}

/// Adds a device that exists only in software and installs its driver. Windows
/// checks the signature and asks whether to trust the publisher.
fn add_device(package: &Path) -> Result<()> {
    unsafe {
        let list = SetupDiCreateDeviceInfoList(&DISPLAY_CLASS, null_mut());
        ensure!(list != INVALID_HANDLE_VALUE as HDEVINFO, last_error("the device cannot be created"));
        let devices = Devices(list);
        let mut device = new_device();
        let name = wide("Display");
        let created = SetupDiCreateDeviceInfoW(
            devices.0,
            name.as_ptr(),
            &DISPLAY_CLASS,
            null(),
            null_mut(),
            DICD_GENERATE_ID,
            &mut device,
        );
        ensure!(created != 0, last_error("the device cannot be created"));
        // A list of texts that ends with an empty one.
        let mut id = wide(HARDWARE_ID);
        id.push(0);
        let size = (id.len() * 2) as u32;
        let named =
            SetupDiSetDeviceRegistryPropertyW(devices.0, &mut device, SPDRP_HARDWAREID, id.as_ptr().cast(), size);
        ensure!(named != 0, last_error("the device cannot be named"));
        let registered = SetupDiCallClassInstaller(DIF_REGISTERDEVICE, devices.0, &device);
        ensure!(registered != 0, last_error("the device cannot be registered"));

        let package = wide(&package.display().to_string());
        let mut needs_restart = 0;
        let installed = UpdateDriverForPlugAndPlayDevicesW(
            null_mut(),
            wide(HARDWARE_ID).as_ptr(),
            package.as_ptr(),
            INSTALLFLAG_FORCE,
            &mut needs_restart,
        );
        ensure!(installed != 0, last_error("Windows did not install the driver"));
    }
    Ok(())
}

fn remove_devices() -> Result<()> {
    unsafe {
        let list = SetupDiGetClassDevsW(&DISPLAY_CLASS, null(), null_mut(), 0);
        ensure!(list != INVALID_HANDLE_VALUE as HDEVINFO, last_error("the devices cannot be listed"));
        let devices = Devices(list);
        for index in 0.. {
            let mut device = new_device();
            if SetupDiEnumDeviceInfo(devices.0, index, &mut device) == 0 {
                break;
            }
            if !device_text(&devices, &device, SPDRP_HARDWAREID).eq_ignore_ascii_case(HARDWARE_ID) {
                continue;
            }
            // Where Windows keeps its copy of the driver, such as oem12.inf.
            let class = format!(r"{CLASS_KEY}\{}", device_text(&devices, &device, SPDRP_DRIVER));
            let package = machine_text(&class, "InfPath");

            let mut parameters = SP_REMOVEDEVICE_PARAMS {
                ClassInstallHeader: SP_CLASSINSTALL_HEADER {
                    cbSize: std::mem::size_of::<SP_CLASSINSTALL_HEADER>() as u32,
                    InstallFunction: DIF_REMOVE,
                },
                Scope: DI_REMOVEDEVICE_GLOBAL,
                HwProfile: 0,
            };
            let header = (&mut parameters as *mut SP_REMOVEDEVICE_PARAMS).cast();
            let size = std::mem::size_of::<SP_REMOVEDEVICE_PARAMS>() as u32;
            // Without parameters, the device is removed all the same.
            SetupDiSetClassInstallParamsW(devices.0, &device, header, size);
            let removed = SetupDiCallClassInstaller(DIF_REMOVE, devices.0, &device);
            ensure!(removed != 0, last_error("the device cannot be removed"));
            if let Some(package) = package {
                // If this fails, an unused copy stays there, which does no harm.
                SetupUninstallOEMInfW(wide(&package).as_ptr(), SUOI_FORCEDELETE, null());
            }
        }
    }
    Ok(())
}

/// A property of a device, or its first text if it is a list. Empty if missing.
unsafe fn device_text(devices: &Devices, device: &SP_DEVINFO_DATA, property: SETUP_DI_REGISTRY_PROPERTY) -> String {
    let mut text = [0u16; 256];
    let size = std::mem::size_of_val(&text) as u32;
    let data = text.as_mut_ptr().cast();
    SetupDiGetDeviceRegistryPropertyW(devices.0, device, property, null_mut(), data, size, null_mut());
    from_wide(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_closest_mode_keeps_the_shape_of_the_screen() {
        let modes: Vec<Mode> = SIZES
            .iter()
            .flat_map(|&(width, height)| [30, 60, 144].map(|frequency| Mode { width, height, frequency }))
            .collect();
        let find = |width, height| {
            let mode = closest(&modes, (width, height)).unwrap();
            assert_eq!(mode.frequency, 60);
            (mode.width, mode.height)
        };
        assert_eq!(find(1366, 768), (1366, 768));
        assert_eq!(find(1920, 1200), (1920, 1200));
        assert_eq!(find(3200, 1800), (2560, 1440));
        assert_eq!(find(2880, 1920), (2736, 1824));
        assert_eq!(find(800, 600), (1024, 768), "nothing fits, so the smallest");
        assert_eq!(closest(&[], (800, 600)), None);
    }

    #[test]
    fn the_settings_list_every_size() {
        let settings = driver_settings();
        assert_eq!(settings.matches("<resolution>").count(), SIZES.len());
        assert!(settings.contains("<count>2</count>"));
    }
}
