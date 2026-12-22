//! The "Stompbox" microphone that games and Discord listen to: a driver that comes with the app.

mod devices;
mod driver;
mod switch;

use std::{thread, time::Duration};

use devices::Defaults;
use windows::Win32::Media::Audio::{eCapture, eRender};

pub use driver::{install_as_admin, uninstall_as_admin};
pub use switch::{Switched, restore, usual_mics};

/// What went wrong, in Windows' own words.
pub type Result<T> = windows::core::Result<T>;

/// The arguments that make the app call [`install_as_admin`] or [`uninstall_as_admin`], after Windows asks for permission.
pub const INSTALL: &str = "install-driver-as-admin";
pub const UNINSTALL: &str = "uninstall-driver-as-admin";

/// The installed driver. Both are Windows' ids for the devices.
pub struct Cable {
    /// Play the finished voice into this one.
    pub speaker: String,
    /// It comes out here.
    pub mic: String,
}

/// None when the driver isn't installed.
pub fn find() -> Result<Option<Cable>> {
    let ends = (devices::find(eRender, driver::NAME)?, devices::find(eCapture, driver::NAME)?);
    Ok(if let (Some(speaker), Some(mic)) = ends { Some(Cable { speaker, mic }) } else { None })
}

/// Gets the microphone ready. If the driver is missing it's installed, and Windows asks the user for permission.
pub fn install() -> Result<Cable> {
    let cable = match find()? {
        Some(cable) => cable,
        None => install_driver()?,
    };
    // The driver can't give the voice with and without enhancements at once. With them on, a game could find the
    // microphone busy because Discord is using it. Every time, as the user can turn them on in Windows.
    devices::turn_off_enhancements(&cable.mic)?;
    Ok(cable)
}

fn install_driver() -> Result<Cable> {
    let defaults = Defaults::now()?;
    driver::run_as_admin(INSTALL)?;
    let cable = wait_for_devices()?;
    // Windows may switch to new devices by itself, a moment after they appear. Nobody asked for that.
    thread::sleep(Duration::from_secs(1));
    defaults.apply()?;
    devices::rename(&cable.mic, "Stompbox")?;
    devices::rename(&cable.speaker, "Stompbox internal")?;
    Ok(cable)
}

pub fn uninstall() -> Result<()> {
    restore()?;
    driver::run_as_admin(UNINSTALL)
}

fn wait_for_devices() -> Result<Cable> {
    for _ in 0..50 {
        if let Some(cable) = find()? {
            return Ok(cable);
        }
        thread::sleep(Duration::from_millis(200));
    }
    Err(windows::core::Error::new(
        windows::Win32::Foundation::E_FAIL,
        "the driver was installed, but its microphone didn't appear. Restarting the PC may help",
    ))
}
