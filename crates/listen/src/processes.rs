use std::collections::HashMap;

use windows::Win32::{
    Foundation::CloseHandle,
    System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
};

/// Every program that's running: its parent, and its file's name in lowercase.
pub struct Processes(HashMap<u32, (u32, String)>);

impl Processes {
    pub fn now() -> windows_core::Result<Self> {
        let mut all = HashMap::new();
        unsafe {
            let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
            let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(list, &mut entry);
            while more.is_ok() {
                let length = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..length]).to_lowercase();
                all.insert(entry.th32ProcessID, (entry.th32ParentProcessID, name));
                more = Process32NextW(list, &mut entry);
            }
            let _ = CloseHandle(list);
        }
        Ok(Self(all))
    }

    pub fn name(&self, id: u32) -> &str {
        self.0.get(&id).map_or("", |(_, name)| name)
    }

    pub fn running(&self, id: u32) -> bool {
        self.0.contains_key(&id)
    }

    /// Itself, then who started it, and so on.
    pub fn line(&self, id: u32) -> impl Iterator<Item = u32> {
        // Windows reuses numbers, so there could be a loop.
        std::iter::successors(Some(id), |id| self.0.get(id).map(|(parent, _)| *parent)).take(32)
    }
}

#[cfg(test)]
impl Processes {
    pub fn fake(all: &[(u32, u32, &str)]) -> Self {
        Self(all.iter().map(|(id, parent, name)| (*id, (*parent, (*name).to_owned()))).collect())
    }
}
