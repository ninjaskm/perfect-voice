use super::*;

pub(super) struct Endpoint {
    pub(super) info: DeviceInfo,
    pub(super) device: IMMDevice,
}

pub(super) fn enumerator() -> Result<IMMDeviceEnumerator, String> {
    // SAFETY: creating the standard device enumerator COM object.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
        .map_err(|err| format!("could not open the Windows audio device list: {err}"))
}

pub(super) fn device_id(device: &IMMDevice) -> Result<String, String> {
    // SAFETY: GetId returns a COM-allocated string we free after copying.
    unsafe {
        let id: PWSTR = device
            .GetId()
            .map_err(|err| format!("could not read an audio device id: {err}"))?;
        let text = id.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id.0 as *const _));
        Ok(text)
    }
}

pub(super) fn friendly_name(device: &IMMDevice) -> String {
    // SAFETY: property store read; the variant frees itself on drop.
    unsafe {
        let store = match device.OpenPropertyStore(STGM_READ) {
            Ok(store) => store,
            Err(_) => return "Unknown device".to_string(),
        };
        match store.GetValue(&PKEY_Device_FriendlyName) {
            Ok(value) => BSTR::try_from(&value)
                .map(|name| name.to_string())
                .unwrap_or_else(|_| "Unknown device".to_string()),
            Err(_) => "Unknown device".to_string(),
        }
    }
}

pub(super) fn enumerate(flow: EDataFlow) -> Result<Vec<Endpoint>, String> {
    let enumerator = enumerator()?;
    // SAFETY: enumerating active endpoints of one direction.
    let collection = unsafe { enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) }
        .map_err(|err| format!("could not list audio devices: {err}"))?;
    let default_id = unsafe { enumerator.GetDefaultAudioEndpoint(flow, eConsole) }
        .ok()
        .and_then(|device| device_id(&device).ok());
    // SAFETY: collection count/item accessors.
    let count = unsafe { collection.GetCount() }
        .map_err(|err| format!("could not count audio devices: {err}"))?;
    let mut endpoints = Vec::new();
    for index in 0..count {
        // SAFETY: index is below the reported count.
        let device = unsafe { collection.Item(index) }
            .map_err(|err| format!("could not read audio device {index}: {err}"))?;
        let id = device_id(&device)?;
        let is_default = default_id.as_deref() == Some(id.as_str());
        let name = friendly_name(&device);
        endpoints.push(Endpoint {
            info: DeviceInfo {
                id,
                name,
                is_default,
            },
            device,
        });
    }
    Ok(endpoints)
}

pub(super) fn infos(endpoints: &[Endpoint]) -> Vec<DeviceInfo> {
    endpoints.iter().map(|e| e.info.clone()).collect()
}

/// Capture and render endpoint lists for the panel selectors.
///
/// Enumeration runs on a dedicated thread: the panel thread belongs
/// to the GUI toolkit and its COM apartment, and device listing
/// should never depend on (or disturb) that mode.
pub fn device_lists() -> Result<(Vec<DeviceInfo>, Vec<DeviceInfo>), String> {
    std::thread::spawn(|| {
        let _com = ComGuard::new()?;
        Ok((infos(&enumerate(eCapture)?), infos(&enumerate(eRender)?)))
    })
    .join()
    .map_err(|_| "the audio device listing thread stopped unexpectedly".to_string())?
}

pub fn list_devices() -> Result<(), String> {
    let (capture, render) = device_lists()?;
    for (title, devices) in [
        ("Capture devices (microphones)", &capture),
        ("Render devices (outputs)", &render),
    ] {
        println!("{title}:");
        if devices.is_empty() {
            println!("  (none)");
        }
        for device in devices {
            let marker = if device.is_default { " (default)" } else { "" };
            println!("  {}{marker}", device.name);
        }
    }
    Ok(())
}
