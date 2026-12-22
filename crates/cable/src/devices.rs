//! Windows' list of microphones and outputs, and which are the default ones.

use std::mem::ManuallyDrop;

use windows::{
    Win32::{
        Devices::FunctionDiscovery::{PKEY_Device_DeviceDesc, PKEY_DeviceInterface_FriendlyName},
        Foundation::PROPERTYKEY,
        Media::Audio::{
            DEVICE_STATE_ACTIVE, EDataFlow, ERole, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eCommunications,
            eConsole, eMultimedia, eRender, PKEY_AudioEndpoint_Disable_SysFx,
        },
        System::Com::{
            CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, STGM_READ,
            StructuredStorage::PROPVARIANT,
        },
        System::Variant::VT_LPWSTR,
    },
    core::{BOOL, GUID, HRESULT, HSTRING, IUnknown, IUnknown_Vtbl, PCWSTR, PWSTR},
};

use crate::Result;

const ROLES: [ERole; 3] = [eConsole, eMultimedia, eCommunications];

fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe {
        // Fails when the thread already uses COM in another way, which works just as well.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
    }
}

fn id(device: &IMMDevice) -> Result<String> {
    unsafe {
        let text = device.GetId()?;
        let id = text.to_string();
        CoTaskMemFree(Some(text.0.cast()));
        Ok(id?)
    }
}

/// The id of the first working device that belongs to `driver`. Users can rename devices, but not this.
pub fn find(flow: EDataFlow, driver: &str) -> Result<Option<String>> {
    unsafe {
        let all = enumerator()?.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        for i in 0..all.GetCount()? {
            let device = all.Item(i)?;
            let name = device.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_DeviceInterface_FriendlyName)?;
            if name.to_string() == driver {
                return id(&device).map(Some);
            }
        }
    }
    Ok(None)
}

pub fn rename(id: &str, name: &str) -> Result<()> {
    let (id, name) = (HSTRING::from(id), HSTRING::from(name));
    // Not `PROPVARIANT::from`, which makes a kind of text that Windows' sound settings can't read.
    let mut value = ManuallyDrop::new(PROPVARIANT::default());
    unsafe {
        let inside = &mut value.Anonymous.Anonymous;
        inside.vt = VT_LPWSTR;
        inside.Anonymous.pwszVal = PWSTR(name.as_ptr().cast_mut());
        policy()?.set_property_value(PCWSTR(id.as_ptr()), false.into(), &PKEY_Device_DeviceDesc, &*value).ok()
    }
}

/// Windows' own changes to the sound, like noise removal.
pub fn turn_off_enhancements(id: &str) -> Result<()> {
    let id = HSTRING::from(id);
    let off = PROPVARIANT::from(1_u32);
    unsafe { policy()?.set_property_value(PCWSTR(id.as_ptr()), true.into(), &PKEY_AudioEndpoint_Disable_SysFx, &off).ok() }
}

/// The default device for each of Windows' three uses, or None if there's no device at all.
pub fn default_mics() -> Result<[Option<String>; 3]> {
    defaults(eCapture)
}

fn defaults(flow: EDataFlow) -> Result<[Option<String>; 3]> {
    let all = enumerator()?;
    Ok(ROLES.map(|role| unsafe { all.GetDefaultAudioEndpoint(flow, role) }.and_then(|d| id(&d)).ok()))
}

pub fn set_defaults(ids: &[Option<String>; 3]) -> Result<()> {
    let policy = policy()?;
    for (id, role) in ids.iter().zip(ROLES) {
        if let Some(id) = id {
            let id = HSTRING::from(id);
            unsafe { policy.set_default_endpoint(PCWSTR(id.as_ptr()), role).ok()? };
        }
    }
    Ok(())
}

pub struct Defaults([[Option<String>; 3]; 2]);

impl Defaults {
    pub fn now() -> Result<Self> {
        Ok(Self([defaults(eRender)?, defaults(eCapture)?]))
    }

    pub fn apply(&self) -> Result<()> {
        self.0.iter().try_for_each(set_defaults)
    }
}

fn policy() -> Result<IPolicyConfig> {
    enumerator()?;
    unsafe { CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL) }
}

const POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// What Windows' own sound settings use. Microsoft doesn't document it, but it has stayed the same since Windows 7
/// and there's no other way to change the default microphone. The order of the functions matters.
#[windows_core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn unused_get_mix_format(&self) -> HRESULT;
    fn unused_get_device_format(&self) -> HRESULT;
    fn unused_reset_device_format(&self) -> HRESULT;
    fn unused_set_device_format(&self) -> HRESULT;
    fn unused_get_processing_period(&self) -> HRESULT;
    fn unused_set_processing_period(&self) -> HRESULT;
    fn unused_get_share_mode(&self) -> HRESULT;
    fn unused_set_share_mode(&self) -> HRESULT;
    fn unused_get_property_value(&self) -> HRESULT;
    fn set_property_value(&self, id: PCWSTR, effects: BOOL, key: *const PROPERTYKEY, value: *const PROPVARIANT) -> HRESULT;
    fn set_default_endpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "needs a PC with audio"]
    fn windows_accepts_a_change_of_default() {
        // To what they already are, so nothing really changes.
        let before = Defaults::now().unwrap();
        before.apply().unwrap();
        assert_eq!(Defaults::now().unwrap().0, before.0);
    }
}
