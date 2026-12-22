//! Installs and removes the driver in `driver/`.

use std::{env, fs, path::PathBuf};

use windows::{
    Win32::{
        Devices::DeviceAndDriverInstallation::*,
        Foundation::{E_FAIL, ERROR_NO_MORE_ITEMS, HWND},
        System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
        UI::{
            Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
            WindowsAndMessaging::SW_HIDE,
        },
    },
    core::{Error, HRESULT, HSTRING, Owned, PCWSTR, w},
};

use crate::Result;

/// These two are in the `.inf`.
pub const NAME: &str = "Unitra Virtual Audio Cable";
const HARDWARE_ID: &str = r"ROOT\UnitraVirtualAudioCable";

const FILES: [(&str, &[u8]); 3] = [
    ("VirtualAudioDriver.inf", include_bytes!("../driver/VirtualAudioDriver.inf")),
    ("VirtualAudioDriver.sys", include_bytes!("../driver/VirtualAudioDriver.sys")),
    ("virtualaudiodriver.cat", include_bytes!("../driver/virtualaudiodriver.cat")),
];

/// Starts this app again with `argument`, as administrator, and waits for it.
pub fn run_as_admin(argument: &str) -> Result<()> {
    let app = HSTRING::from(env::current_exe()?.as_path());
    let argument = HSTRING::from(argument);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(app.as_ptr()),
        lpParameters: PCWSTR(argument.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    let mut code = 0;
    unsafe {
        ShellExecuteExW(&mut info)?;
        let process = Owned::new(info.hProcess);
        WaitForSingleObject(*process, INFINITE);
        GetExitCodeProcess(*process, &mut code)?;
    }
    // The other process has no window to explain itself in, so it exits with Windows' error code.
    HRESULT(code as i32).ok()
}

pub fn install_as_admin() -> Result<()> {
    let files = Files::unpack()?;
    let existing = devices()?;
    let created = if existing.1.is_empty() { Some(create_device()?) } else { None };
    let id = HSTRING::from(HARDWARE_ID);
    let installed = unsafe { UpdateDriverForPlugAndPlayDevicesW(None, &id, &files.inf(), INSTALLFLAG_FORCE, None) };
    if let (Err(_), Some((list, device))) = (&installed, &created) {
        // Don't leave a device without a driver behind.
        let _ = unsafe { DiUninstallDevice(HWND::default(), **list, device, 0, None) };
    }
    installed
}

pub fn uninstall_as_admin() -> Result<()> {
    let files = Files::unpack()?;
    let (list, found) = devices()?;
    for device in &found {
        unsafe { DiUninstallDevice(HWND::default(), *list, device, 0, None)? };
    }
    unsafe { DiUninstallDriverW(None, &files.inf(), DIUNINSTALLDRIVER_FLAGS(0), None) }
}

/// A pretend device for the driver to belong to, like a sound card that was just plugged in.
fn create_device() -> Result<(Owned<HDEVINFO>, SP_DEVINFO_DATA)> {
    let mut device = empty();
    // A list of texts, so there's an extra zero at the end.
    let id: Vec<u8> = HARDWARE_ID.encode_utf16().chain([0, 0]).flat_map(u16::to_le_bytes).collect();
    unsafe {
        let list = Owned::new(SetupDiCreateDeviceInfoList(Some(&GUID_DEVCLASS_MEDIA), None)?);
        SetupDiCreateDeviceInfoW(*list, w!("MEDIA"), &GUID_DEVCLASS_MEDIA, PCWSTR::null(), None, DICD_GENERATE_ID, Some(&mut device))?;
        SetupDiSetDeviceRegistryPropertyW(*list, &mut device, SPDRP_HARDWAREID, Some(&id))?;
        SetupDiCallClassInstaller(DIF_REGISTERDEVICE, *list, Some(&device))?;
        Ok((list, device))
    }
}

/// The driver's devices that exist already.
fn devices() -> Result<(Owned<HDEVINFO>, Vec<SP_DEVINFO_DATA>)> {
    let mut found = Vec::new();
    unsafe {
        let list = Owned::new(SetupDiGetClassDevsW(Some(&GUID_DEVCLASS_MEDIA), None, None, SETUP_DI_GET_CLASS_DEVS_FLAGS(0))?);
        for i in 0.. {
            let mut device = empty();
            match SetupDiEnumDeviceInfo(*list, i, &mut device) {
                Err(e) if e.code() == ERROR_NO_MORE_ITEMS.to_hresult() => break,
                other => other?,
            }
            let mut ids = [0; 1024];
            // Devices without an id, or with a very long one, aren't ours.
            if SetupDiGetDeviceRegistryPropertyW(*list, &device, SPDRP_HARDWAREID, None, Some(&mut ids), None).is_err() {
                continue;
            }
            let ids: Vec<u16> = ids.as_chunks().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
            if ids.split(|c| *c == 0).any(|id| String::from_utf16_lossy(id).eq_ignore_ascii_case(HARDWARE_ID)) {
                found.push(device);
            }
        }
        Ok((list, found))
    }
}

fn empty() -> SP_DEVINFO_DATA {
    SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() }
}

/// The driver, unpacked from the app for as long as this exists. Windows makes its own copy.
struct Files(PathBuf);

impl Files {
    fn unpack() -> Result<Self> {
        let folder = env::temp_dir().join(format!("stompbox-driver-{}", std::process::id()));
        // Fails if it's there already, so nobody else can have prepared it.
        fs::create_dir(&folder).map_err(|e| Error::new(E_FAIL, format!("{}: {e}", folder.display())))?;
        let files = Self(folder);
        for (name, contents) in FILES {
            fs::write(files.0.join(name), contents)?;
        }
        Ok(files)
    }

    fn inf(&self) -> HSTRING {
        HSTRING::from(self.0.join(FILES[0].0).as_path())
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_driver_is_the_one_microsoft_signed() {
        let inf: Vec<u16> = FILES[0].1.as_chunks().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
        let inf = String::from_utf16(&inf).unwrap();
        assert!(inf.contains(HARDWARE_ID) && inf.contains(NAME));
        // Git changing the line endings would break the signature.
        assert_eq!(FILES.map(|(_, contents)| contents.len()), [14710, 70336, 12934]);
    }

    #[test]
    fn devices_can_be_listed() {
        devices().unwrap();
    }
}
