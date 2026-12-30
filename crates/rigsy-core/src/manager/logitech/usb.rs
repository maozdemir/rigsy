use super::*;
use hidapi::HidDevice;

pub(in crate::manager) fn scan(
    shared: &Arc<Shared>,
    api: &HidApi,
    endpoints: &mut HashMap<CString, Endpoint>,
    mut names_long_output: impl FnMut(&DeviceInfo) -> bool,
) {
    endpoints.retain(|path, endpoint| {
        endpoint.alive() && api.device_list().any(|d| d.path() == path.as_c_str())
    });

    for d in api
        .device_list()
        .filter(|d| d.vendor_id() == catalog::VID_LOGITECH)
    {
        let receiver = d.product_id() == catalog::LIGHTSPEED_RECEIVER;
        let path = d.path().to_string_lossy().to_ascii_lowercase();
        let windows_receiver = cfg!(windows) && receiver;
        let long = if windows_receiver {
            path.contains("&mi_02&col02#")
        } else {
            (receiver || d.product_id() == 0xc098)
                && matches!(d.usage_page(), 0xff00 | 0xff43)
                && names_long_output(d)
        };
        if !long || endpoints.contains_key(d.path()) {
            continue;
        }

        // Write only to the long collection. Read the long handle and the
        // short sibling because a long request can get a short reply/error.
        // On hidraw both sizes can arrive on the same handle.
        let short = cfg!(windows)
            .then(|| short_sibling(api, d, receiver, &mut names_long_output))
            .flatten();
        let io = d.open_device(api).and_then(|long| {
            let short = short.map(|d| d.open_device(api)).transpose()?;
            Ok(Usb {
                long,
                short,
                short_first: false,
            })
        });
        match io {
            Ok(io) => {
                endpoints.insert(
                    d.path().to_owned(),
                    Endpoint::spawn(
                        shared,
                        d.path().to_string_lossy().into_owned(),
                        Box::new(io),
                        receiver,
                    ),
                );
            }
            Err(e) => *shared.problem.lock().unwrap() = Some(e.to_string()),
        }
    }
}

fn short_sibling<'a>(
    api: &'a HidApi,
    long: &DeviceInfo,
    receiver: bool,
    names_long_output: &mut impl FnMut(&DeviceInfo) -> bool,
) -> Option<&'a DeviceInfo> {
    let long_path = long.path().to_string_lossy().to_ascii_lowercase();
    let long_parent = collection_parent(&long_path)?;
    api.device_list().find(|d| {
        let path = d.path().to_string_lossy().to_ascii_lowercase();
        d.vendor_id() == long.vendor_id()
            && d.product_id() == long.product_id()
            && d.interface_number() == long.interface_number()
            && path != long_path
            && collection_parent(&path) == Some(long_parent)
            && if receiver {
                path.contains("&mi_02&col01#")
            } else {
                matches!(d.usage_page(), 0xff00 | 0xff43) && !names_long_output(d)
            }
    })
}

fn collection_parent(path: &str) -> Option<&str> {
    // The instance's final component identifies the collection. The
    // preceding components identify the same USB interface on this unit.
    path.split('#')
        .nth(2)?
        .rsplit_once('&')
        .map(|(parent, _)| parent)
}

struct Usb {
    long: HidDevice,
    short: Option<HidDevice>,
    short_first: bool,
}

impl Usb {
    fn read(device: &HidDevice) -> Result<Option<Vec<u8>>, TransportError> {
        let mut bytes = [0u8; 256];
        let len = device.read_timeout(&mut bytes, 0)?;
        let len = if len == 20 && bytes[0] == 0x10 && bytes[7..20].iter().all(|b| *b == 0) {
            7
        } else {
            len
        };
        Ok((len > 0).then(|| bytes[..len].to_vec()))
    }
}

impl Transport for Usb {
    fn send(&mut self, report: &Report) -> Result<(), TransportError> {
        if self.long.write(&report.bytes)? < report.bytes.len() {
            return Err(TransportError("short HID++ output write".into()));
        }
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        let Some(short) = &self.short else {
            return Self::read(&self.long);
        };
        self.short_first = !self.short_first;
        let (first, second) = if self.short_first {
            (short, &self.long)
        } else {
            (&self.long, short)
        };
        match Self::read(first)? {
            Some(bytes) => Ok(Some(bytes)),
            None => Self::read(second),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::collection_parent;

    #[test]
    fn pairs_collections_of_one_receiver() {
        assert_eq!(
            collection_parent(r"hid#vid_046d&pid_c547&mi_02&col02#8&361eff9&0&0001#{guid}"),
            collection_parent(r"hid#vid_046d&pid_c547&mi_02&col01#8&361eff9&0&0000#{guid}")
        );
        assert_ne!(
            collection_parent(r"hid#receiver#8&361eff9&0&0001#{guid}"),
            collection_parent(r"hid#receiver#8&461eff9&0&0001#{guid}")
        );
    }
}
