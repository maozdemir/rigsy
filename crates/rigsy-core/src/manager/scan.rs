use super::*;

pub(super) fn scan_demo(shared: &Shared) {
    if shared.devices.lock().unwrap().is_empty() {
        for slug in DEMO_MODELS {
            let model = catalog::by_slug(slug).expect("demo model is in the catalogue");
            if !model.has_logitech_battery() {
                add(shared, model, format!("sim:{slug}"), Ok(Box::new(Sim::new(model.protocol))));
            }
        }
    }
}

fn matches(rule: &Iface, d: &DeviceInfo) -> bool {
    rule.number.is_none_or(|n| n == d.interface_number())
        && rule.usage_page.is_none_or(|u| u == d.usage_page())
        && rule.usage.is_none_or(|u| u == d.usage())
}

/// Which paths take a model's commands. Windows gives each HID collection a path
/// of its own and refuses reports sent to the wrong one, so the descriptor has
/// to say. Remembered, because finding out means opening the device.
pub(super) type Speaks = HashMap<CString, bool>;

fn speaks(api: &HidApi, known: &mut Speaks, model: &Model, d: &DeviceInfo) -> bool {
    let Some(id) = model.protocol.command_report() else {
        return false;
    };
    if let Some(yes) = known.get(d.path()) {
        return *yes;
    }
    let mut buf = [0u8; hidapi::MAX_REPORT_DESCRIPTOR_SIZE];
    let Ok(n) = d.open_device(api).and_then(|dev| dev.get_report_descriptor(&mut buf)) else {
        return false;
    };
    let yes = declares_output(&buf[..n], id);
    known.insert(d.path().to_owned(), yes);
    yes
}

/// Picks the paths to open for one model: every interface that satisfies the
/// first rule that matches anything.
fn pick<'a>(
    model: &Model,
    found: &[&'a DeviceInfo],
    mut speaks: impl FnMut(&DeviceInfo) -> bool,
) -> Vec<&'a DeviceInfo> {
    for rule in model.ifaces {
        let mut hits: Vec<&DeviceInfo> = found.iter().copied().filter(|d| matches(rule, d)).collect();
        if hits.is_empty() {
            continue;
        }
        if rule.number.is_none() && rule.usage.is_none() {
            // Nothing pins the interface down: prefer the one that declares the
            // command report, then a vendor-defined one; keep one per unit.
            hits.sort_by_cached_key(|d| (!speaks(d), d.usage_page() < 0xff00, d.interface_number()));
            let mut seen = HashSet::new();
            hits.retain(|d| seen.insert((d.product_id(), d.serial_number().map(str::to_owned))));
        }
        // One path can be listed once per top-level collection.
        let mut seen = HashSet::new();
        hits.retain(|d| seen.insert(d.path().to_owned()));
        return hits;
    }
    Vec::new()
}

pub(super) fn scan_usb(
    shared: &Arc<Shared>,
    api: &mut Option<HidApi>,
    known: &mut Speaks,
    endpoints: &mut HashMap<CString, logitech::Endpoint>,
) -> Result<(), hidapi::HidError> {
    let api = match api {
        Some(a) => {
            a.refresh_devices()?;
            a
        }
        None => api.insert(HidApi::new()?),
    };
    *shared.problem.lock().unwrap() = None;

    known.retain(|path, _| api.device_list().any(|d| d.path() == path.as_c_str()));
    logitech::scan(shared, api, endpoints, |d| speaks(api, known, catalog::by_slug(catalog::G502_X).unwrap(), d));

    let mut by_model: HashMap<(&'static str, u16), (&'static Model, Vec<&DeviceInfo>)> = HashMap::new();
    let mut unknown = HashSet::new();
    for d in api.device_list() {
        let (vid, pid) = (d.vendor_id(), d.product_id());
        let model = catalog::by_usb(vid, pid);
        if let Some(m) = model.filter(|m| !m.has_logitech_battery()) {
            by_model.entry((m.slug, pid)).or_insert_with(|| (m, Vec::new())).1.push(d);
        } else if !catalog::unmanaged_light(vid, pid).is_some_and(|rule| matches(&rule, d))
            && d.product_string().is_some_and(|n| n.to_lowercase().contains("hyperx"))
        {
            let name = d.product_string().unwrap_or_default().trim().to_string();
            unknown.insert(Unrecognised { vid, pid, name });
        }
    }
    let mut unknown: Vec<_> = unknown.into_iter().collect();
    unknown.sort_by(|a, b| a.name.cmp(&b.name));
    *shared.unrecognised.lock().unwrap() = unknown;

    let mut present: Vec<_> = by_model
        .values()
        .flat_map(|(m, found)| pick(m, found, |d| speaks(api, known, m, d)).into_iter()
            .map(|d| (*m, d.product_id(), d.path().to_owned())))
        .collect();
    sort_present(&mut present);

    // Drop what was unplugged or stopped answering; blocked devices are tried
    // again each scan, so fixing permissions needs no restart.
    let gone: Vec<Arc<Device>> = {
        let mut devices = shared.devices.lock().unwrap();
        let keep = |d: &Arc<Device>| {
            d.model.has_logitech_battery() || d.alive()
                && !matches!(d.status().link, Link::Blocked(_))
                && present.iter().any(|(_, _, p)| p.to_string_lossy() == d.path)
        };
        let (kept, gone) = devices.drain(..).partition(keep);
        *devices = kept;
        gone
    };
    for d in gone {
        d.stop();
    }

    for (model, _, path) in present {
        let name = path.to_string_lossy().into_owned();
        if shared.devices.lock().unwrap().iter().any(|d| d.path == name) {
            continue;
        }
        let link = api.open_path(&path)
            .map(|dev| {
                let hid = Hid::new(dev);
                let hid = if model.protocol.single_write_audio() {
                    hid.with_output_only()
                } else {
                    hid
                };
                Box::new(hid) as Box<dyn Transport>
            })
            .map_err(|e| e.to_string());
        add(shared, model, name, link);
    }
    Ok(())
}

fn sort_present(present: &mut [(&Model, u16, CString)]) {
    // The order in which units are added determines their profile IDs.
    present.sort_unstable_by(|(_, pid_a, path_a), (_, pid_b, path_b)| {
        (pid_a, path_a).cmp(&(pid_b, path_b))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_follow_pid_then_path() {
        let shared = Shared::default();
        let model = catalog::by_slug("cloud-iii-wireless").unwrap();
        let mut present = [(0x0c9d, "a"), (0x05b7, "z"), (0x05b7, "b")]
            .map(|(pid, path)| (model, pid, CString::new(path).unwrap()));
        sort_present(&mut present);
        for (model, _, path) in present {
            add(&shared, model, path.into_string().unwrap(), Err("test".into()));
        }
        let devices = shared.devices.into_inner().unwrap();
        let assignments: Vec<_> = devices.iter().map(|d| (d.id.as_str(), d.path.as_str())).collect();
        for device in &devices {
            device.stop();
        }
        assert_eq!(assignments, [
            ("cloud-iii-wireless", "b"),
            ("cloud-iii-wireless#2", "z"),
            ("cloud-iii-wireless#3", "a"),
        ]);
    }

    #[test]
    fn older_cloud_iii_wireless_allows_feature_fallback() {
        for pid in [0x05b7, 0x0c9d] {
            assert!(!catalog::by_usb(catalog::VID_HP, pid).unwrap().protocol.single_write_audio());
        }
        assert!(catalog::by_usb(catalog::VID_HP, 0x0fcc).unwrap().protocol.single_write_audio());
    }
}
