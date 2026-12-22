use windows::Win32::{
    Foundation::{HWND, LPARAM},
    Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
    UI::WindowsAndMessaging::{
        EnumChildWindows, EnumWindows, GW_OWNER, GWL_EXSTYLE, GetClassNameW, GetWindow, GetWindowLongW, GetWindowTextW,
        GetWindowThreadProcessId, IsWindowVisible, WS_EX_TOOLWINDOW,
    },
};
use windows_core::BOOL;

use crate::{capture::CALLS, processes::Processes};

/// A window someone could choose.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub id: isize,
    pub process: u32,
    pub title: String,
    /// Its file's name without ".exe", like "chrome".
    pub program: String,
}

/// Those in the taskbar, the one in front first. Without this program's own, and without calls.
pub fn open() -> Vec<Window> {
    let mut handles = Vec::<HWND>::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&raw mut handles as isize));
    }
    let Ok(processes) = Processes::now() else { return Vec::new() };
    handles.into_iter().filter_map(|window| describe(window, &processes)).collect()
}

/// The one with this id, if it could still be chosen.
pub fn find(id: isize) -> Option<Window> {
    open().into_iter().find(|window| window.id == id)
}

unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
    unsafe { (*(list.0 as *mut Vec<HWND>)).push(window) };
    true.into()
}

fn describe(window: HWND, processes: &Processes) -> Option<Window> {
    unsafe {
        let small = GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
        if !IsWindowVisible(window).as_bool() || small || GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.is_invalid()) {
            return None;
        }
        // Apps from the store that sleep, and windows on other desktops.
        let mut cloaked = 0_u32;
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        if cloaked != 0 {
            return None;
        }
    }
    let title = text(|buffer| unsafe { GetWindowTextW(window, buffer) });
    if title.is_empty() {
        return None;
    }
    let class = text(|buffer| unsafe { GetClassNameW(window, buffer) });
    let mut process = owner(window);
    if class == "ApplicationFrameWindow" {
        // Windows draws the frame of apps from the store. The app itself is inside.
        let mut search = (process, 0_u32);
        let _ = unsafe { EnumChildWindows(Some(window), Some(other_process), LPARAM(&raw mut search as isize)) };
        if search.1 == 0 {
            return None;
        }
        process = search.1;
    }
    if class == "Progman" || processes.line(process).any(|id| id == std::process::id()) {
        return None;
    }
    if CALLS.contains(&processes.name(process)) {
        return None;
    }
    let program = processes.name(process).trim_end_matches(".exe").to_owned();
    Some(Window { id: window.0 as isize, process, title, program })
}

fn text(read: impl Fn(&mut [u16]) -> i32) -> String {
    let mut buffer = [0; 256];
    let length = read(&mut buffer).max(0) as usize;
    String::from_utf16_lossy(&buffer[..length]).trim().to_owned()
}

fn owner(window: HWND) -> u32 {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process
}

unsafe extern "system" fn other_process(window: HWND, search: LPARAM) -> BOOL {
    let (frame, found) = unsafe { &mut *(search.0 as *mut (u32, u32)) };
    let process = owner(window);
    if process != *frame {
        *found = process;
    }
    (*found == 0).into()
}
