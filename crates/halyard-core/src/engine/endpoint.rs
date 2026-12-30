use std::collections::HashMap;

use windows::{
    core::{Interface, Result as WinResult, HSTRING, PWSTR},
    Win32::{
        Devices::{
            DeviceAndDriverInstallation::{
                CM_Get_Device_IDW, CM_Get_Parent, CM_Locate_DevNodeW, CM_LOCATE_DEVNODE_NORMAL,
                CR_SUCCESS,
            },
            FunctionDiscovery::{PKEY_Device_FriendlyName, PKEY_Device_InstanceId},
        },
        Foundation::{ERROR_NOT_FOUND, PROPERTYKEY},
        Media::Audio::{
            eCapture, eCommunications, eConsole, eMultimedia, eRender, EDataFlow, ERole,
            IDeviceTopology, IMMDevice, IMMDeviceEnumerator, IMMEndpoint, MMDeviceEnumerator,
            DEVICE_STATE_ACTIVE,
        },
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
            StructuredStorage::{PropVariantClear, PropVariantToStringAlloc},
            CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ,
        },
        UI::Shell::PropertiesSystem::IPropertyStore,
    },
};

use super::{
    output::{is_virtual, DefaultAudio, DefaultEndpoint, Direction, ROLE_COUNT},
    policy_config, Endpoints,
};

const SPATIAL: &str = "NGENUITY - 8 Channel Spatial";
const ROLES: [ERole; ROLE_COUNT] = [eConsole, eMultimedia, eCommunications];

struct Endpoint {
    id: Option<String>,
    name: String,
    usb: Option<(u16, u16)>,
}

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        // Paired with the successful initialization on this worker thread.
        unsafe { CoUninitialize() };
    }
}

type UsbIds = HashMap<String, Option<(u16, u16)>>;

pub(super) struct Discovery {
    enumerator: IMMDeviceEnumerator,
    usb_ids: UsbIds,
    _apartment: Apartment,
}

impl Discovery {
    pub(super) fn new() -> WinResult<Self> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        let apartment = Apartment;
        Ok(Self {
            enumerator: unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? },
            usb_ids: HashMap::new(),
            _apartment: apartment,
        })
    }

    pub(super) fn discover(&mut self) -> WinResult<Endpoints> {
        let render = active(&self.enumerator, eRender, &mut self.usb_ids)?;
        let capture = active(&self.enumerator, eCapture, &mut self.usb_ids)?;
        Ok(Endpoints {
            spatial: render.iter().any(|e| {
                e.name == SPATIAL
                    || e.name
                        .strip_prefix(SPATIAL)
                        .is_some_and(|s| s.starts_with(" ("))
            }),
            output: headset(&render).map(|e| e.name.clone()),
            input: headset(&capture).map(|e| e.name.clone()),
        })
    }
}

impl DefaultAudio for Discovery {
    fn default_endpoint(
        &self,
        direction: Direction,
        role: usize,
    ) -> Result<Option<DefaultEndpoint>, String> {
        // SAFETY: The enumerator and returned device belong to this COM apartment.
        unsafe {
            let dev = match self.enumerator.GetDefaultAudioEndpoint(flow(direction), ROLES[role]) {
                Ok(dev) => dev,
                Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => return Ok(None),
                Err(e) => return Err(e.to_string()),
            };
            let id = owned_string(dev.GetId().map_err(|e| e.to_string())?)
                .ok_or("Windows did not report the default audio device ID.")?;
            let store = dev.OpenPropertyStore(STGM_READ).map_err(|e| e.to_string())?;
            let name = property(&store, &PKEY_Device_FriendlyName)
                .ok_or("Windows did not report the default audio device name.")?;
            Ok(Some(DefaultEndpoint { id, name }))
        }
    }

    fn headset_endpoint(&mut self, direction: Direction) -> Result<Option<String>, String> {
        let endpoints = active(&self.enumerator, flow(direction), &mut self.usb_ids)
            .map_err(|e| e.to_string())?;
        Ok(headset(&endpoints).and_then(|e| e.id.clone()))
    }

    fn active_endpoint(&self, direction: Direction, id: &str) -> Result<bool, String> {
        // SAFETY: The endpoint ID lives through GetDevice, and the returned COM
        // interfaces are only used in the discovery worker's apartment.
        unsafe {
            let dev = match self.enumerator.GetDevice(&HSTRING::from(id)) {
                Ok(dev) => dev,
                Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => return Ok(false),
                Err(e) => return Err(e.to_string()),
            };
            let endpoint: IMMEndpoint = dev.cast().map_err(|e| e.to_string())?;
            Ok(endpoint.GetDataFlow().map_err(|e| e.to_string())? == flow(direction)
                && dev.GetState().map_err(|e| e.to_string())? == DEVICE_STATE_ACTIVE)
        }
    }

    fn set_default_endpoint(
        &self,
        _direction: Direction,
        role: usize,
        id: &str,
    ) -> Result<(), String> {
        policy_config::set_default(id, ROLES[role]).map_err(|e| e.to_string())
    }
}

fn flow(direction: Direction) -> EDataFlow {
    match direction {
        Direction::Render => eRender,
        Direction::Capture => eCapture,
    }
}

fn active(
    en: &IMMDeviceEnumerator,
    flow: EDataFlow,
    usb_ids: &mut UsbIds,
) -> WinResult<Vec<Endpoint>> {
    let list = unsafe { en.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)? };
    let mut out = Vec::new();
    for index in 0..unsafe { list.GetCount()? } {
        let Ok(dev) = (unsafe { list.Item(index) }) else {
            continue;
        };
        let Ok(store) = (unsafe { dev.OpenPropertyStore(STGM_READ) }) else {
            continue;
        };
        let Some(name) = property(&store, &PKEY_Device_FriendlyName) else {
            continue;
        };
        let resolve = || {
            property(&store, &PKEY_Device_InstanceId)
                .and_then(|id| ancestor_usb(&id))
                .or_else(|| adapter_usb(&dev))
        };
        let id = unsafe { dev.GetId() }.ok().and_then(owned_string);
        let usb = match &id {
            Some(id) => *usb_ids.entry(id.clone()).or_insert_with(resolve),
            None => resolve(),
        };
        out.push(Endpoint { id, name, usb });
    }
    Ok(out)
}

fn headset(endpoints: &[Endpoint]) -> Option<&Endpoint> {
    cloud(endpoints.iter().filter(|e| !is_virtual(&e.name)))
}

fn cloud<'a>(mut endpoints: impl Iterator<Item = &'a Endpoint> + Clone) -> Option<&'a Endpoint> {
    endpoints
        .clone()
        .find(|e| matches!(e.usb, Some((0x03f0, 0x06be | 0x02cc))))
        .or_else(|| {
            endpoints
                .find(|e| e.usb.is_none() && e.name.to_ascii_lowercase().contains("cloud iii s"))
        })
}

fn property(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<String> {
    // Property stores transfer the PROPVARIANT and the string allocation to us.
    unsafe {
        let mut variant = store.GetValue(key).ok()?;
        let string = PropVariantToStringAlloc(&variant);
        let _ = PropVariantClear(&mut variant);
        owned_string(string.ok()?)
    }
}

fn owned_string(value: PWSTR) -> Option<String> {
    if value.is_null() {
        return None;
    }
    // The Core Audio and property APIs return NUL-terminated task allocations.
    unsafe {
        let result = value.to_string().ok();
        CoTaskMemFree(Some(value.0.cast()));
        result.filter(|s| !s.is_empty())
    }
}

fn adapter_usb(device: &IMMDevice) -> Option<(u16, u16)> {
    // The first topology connector points to the underlying audio adapter.
    let id = unsafe {
        let topology: IDeviceTopology = device.Activate(CLSCTX_ALL, None).ok()?;
        owned_string(
            topology
                .GetConnector(0)
                .ok()?
                .GetDeviceIdConnectedTo()
                .ok()?,
        )?
    };
    usb_id(&id).or_else(|| {
        let instance = adapter_instance(&id)?;
        usb_id(&instance).or_else(|| ancestor_usb(&instance))
    })
}

fn adapter_instance(id: &str) -> Option<String> {
    let (_, path) = id.split_once(r"\\?\")?;
    let (instance, _) = path.rsplit_once("#{")?;
    Some(instance.replace('#', "\\"))
}

#[test]
fn topology_prefix_is_removed_before_looking_up_the_adapter() {
    let expected = Some(r"HDAUDIO\FUNC_01\INSTANCE".into());
    assert_eq!(
        adapter_instance(r"\\?\HDAUDIO#FUNC_01#INSTANCE#{class}"),
        expected
    );
    assert_eq!(
        adapter_instance(r"{2}.\\?\HDAUDIO#FUNC_01#INSTANCE#{class}"),
        expected
    );
    assert_eq!(adapter_instance(r"HDAUDIO#FUNC_01#INSTANCE#{class}"), None);
}

fn ancestor_usb(id: &str) -> Option<(u16, u16)> {
    let mut id_w: Vec<_> = id.encode_utf16().chain([0]).collect();
    let mut node = 0;
    if unsafe {
        CM_Locate_DevNodeW(
            &mut node,
            PWSTR(id_w.as_mut_ptr()),
            CM_LOCATE_DEVNODE_NORMAL,
        )
    } != CR_SUCCESS
    {
        return usb_id(id);
    }
    let mut buf = [0; 256];
    // Stop at the nearest USB device so a parent hub can't replace its PID.
    for _ in 0..32 {
        if unsafe { CM_Get_Device_IDW(node, &mut buf, 0) } == CR_SUCCESS {
            let len = buf.iter().position(|&c| c == 0)?;
            if let Some(usb) = usb_id(&String::from_utf16_lossy(&buf[..len])) {
                return Some(usb);
            }
        }
        let mut parent = 0;
        if unsafe { CM_Get_Parent(&mut parent, node, 0) } != CR_SUCCESS {
            break;
        }
        node = parent;
    }
    None
}

fn usb_id(id: &str) -> Option<(u16, u16)> {
    let id = id.to_ascii_uppercase();
    let id = id
        .strip_prefix("USB\\")
        .or_else(|| id.strip_prefix(r"\\?\USB#"))?;
    let part = id.split(['\\', '#']).next()?;
    let number = |prefix| {
        let hex = part.split('&').find_map(|s| s.strip_prefix(prefix))?;
        if hex.len() != 4 {
            return None;
        }
        u16::from_str_radix(hex, 16).ok()
    };
    Some((number("VID_")?, number("PID_")?))
}
