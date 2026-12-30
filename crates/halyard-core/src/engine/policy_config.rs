use windows::{
    core::{interface, IUnknown, IUnknown_Vtbl, Result, GUID, HRESULT, PCWSTR},
    Win32::{
        Media::Audio::ERole,
        System::Com::{CoCreateInstance, CLSCTX_ALL},
    },
};

const POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

// The first ten slots after IUnknown are reserved here and never called.
#[interface("F8679F50-850A-41CF-9C72-430F290290C8")]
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
    fn unused_set_property_value(&self) -> HRESULT;
    // IPolicyConfig::SetDefaultEndpoint
    fn set_default_endpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
}

pub(super) fn set_default(id: &str, role: ERole) -> Result<()> {
    let id: Vec<_> = id.encode_utf16().chain([0]).collect();
    // SAFETY: The discovery worker has initialized COM on this thread, and
    // CoCreateInstance requests the exact IPolicyConfig IID above.
    let policy: IPolicyConfig = unsafe { CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)? };
    // SAFETY: The slot and signature match IPolicyConfig, and the endpoint ID
    // is a NUL-terminated UTF-16 buffer that lives through the call.
    unsafe { policy.set_default_endpoint(PCWSTR(id.as_ptr()), role).ok() }
}
