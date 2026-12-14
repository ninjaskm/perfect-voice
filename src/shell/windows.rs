//! WASAPI capture/render loop (Windows only).
//!
//! Thin COM layer: enumerate endpoints, open the chosen microphone
//! and render device in shared mode with their own mix formats, and
//! move samples through the pure `Pipeline`. All matching,
//! conversion and frame logic lives in the tested pure modules;
//! this file only talks to the operating system and turns failures
//! into clear English errors. See SPEC-002.

use super::cli::Options;
use super::convert::{decode_to_mono, encode_from_mono, PcmFormat, SampleKind};
use super::device::{select_device, vb_cable_missing, DeviceInfo};
use super::pipeline::Pipeline;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::core::{BSTR, PWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::BOOL;
use windows::Win32::Media::Audio::{
    eCapture, eConsole, eRender, EDataFlow, IAudioCaptureClient, IAudioClient, IAudioRenderClient,
    IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED,
    DEVICE_STATE_ACTIVE, WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED, STGM_READ,
};
use windows::Win32::System::Console::SetConsoleCtrlHandler;

/// AUDCLNT_BUFFERFLAGS_SILENT: the packet/buffer is silence.
const BUFFER_SILENT: u32 = 0x2;
/// AUDCLNT_E_DEVICE_INVALIDATED: endpoint unplugged or disabled.
const DEVICE_INVALIDATED: i32 = 0x8889_0004u32 as i32;

static RUNNING: AtomicBool = AtomicBool::new(true);

unsafe extern "system" fn ctrl_handler(_event: u32) -> BOOL {
    RUNNING.store(false, Ordering::SeqCst);
    BOOL(1)
}

/// Keeps COM initialized for the scope and releases it on drop.
struct ComGuard;

impl ComGuard {
    fn new() -> Result<Self, String> {
        // SAFETY: standard COM initialization for this thread.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .map_err(|err| format!("could not initialize Windows audio (COM): {err}"))?;
        Ok(Self)
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        // SAFETY: balances the CoInitializeEx in ComGuard::new.
        unsafe { CoUninitialize() };
    }
}

struct Endpoint {
    info: DeviceInfo,
    device: IMMDevice,
}

fn enumerator() -> Result<IMMDeviceEnumerator, String> {
    // SAFETY: creating the standard device enumerator COM object.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
        .map_err(|err| format!("could not open the Windows audio device list: {err}"))
}

fn device_id(device: &IMMDevice) -> Result<String, String> {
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

fn friendly_name(device: &IMMDevice) -> String {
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

fn enumerate(flow: EDataFlow) -> Result<Vec<Endpoint>, String> {
    let enumerator = enumerator()?;
    // SAFETY: enumerating active endpoints of one direction.
    let collection = unsafe { enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) }
        .map_err(|err| format!("could not list audio devices: {err}"))?;
    // The default endpoint id marks which listed device is default;
    // a missing default is not fatal here, selection reports it.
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

fn infos(endpoints: &[Endpoint]) -> Vec<DeviceInfo> {
    endpoints.iter().map(|e| e.info.clone()).collect()
}

pub fn list_devices() -> Result<(), String> {
    let _com = ComGuard::new()?;
    for (title, flow) in [
        ("Capture devices (microphones)", eCapture),
        ("Render devices (outputs)", eRender),
    ] {
        println!("{title}:");
        let endpoints = enumerate(flow)?;
        if endpoints.is_empty() {
            println!("  (none)");
        }
        for endpoint in &endpoints {
            let marker = if endpoint.info.is_default {
                " (default)"
            } else {
                ""
            };
            println!("  {}{marker}", endpoint.info.name);
        }
    }
    Ok(())
}

/// Reduces a WAVEFORMATEX mix format to the pure conversion format.
fn parse_format(format: &WAVEFORMATEX) -> Result<PcmFormat, String> {
    // WAVE_FORMAT_PCM = 1, WAVE_FORMAT_IEEE_FLOAT = 3,
    // WAVE_FORMAT_EXTENSIBLE = 0xFFFE with the real tag in the
    // SubFormat GUID's first field.
    // WAVEFORMATEX is packed: copy fields before using them.
    let format_tag = format.wFormatTag;
    let bits_per_sample = format.wBitsPerSample;
    let sample_rate = format.nSamplesPerSec;
    let channels = format.nChannels;
    let tag = match format_tag {
        0xFFFE => {
            // SAFETY: extensible formats carry the larger struct.
            let extensible =
                unsafe { &*(format as *const WAVEFORMATEX as *const WAVEFORMATEXTENSIBLE) };
            let sub_format = extensible.SubFormat;
            sub_format.data1 as u16
        }
        tag => tag,
    };
    let kind = match (tag, bits_per_sample) {
        (3, 32) => SampleKind::Float32,
        (1, 16) => SampleKind::Int16,
        (1, 24) => SampleKind::Int24,
        (1, 32) => SampleKind::Int32,
        _ => {
            return Err(format!(
                "unsupported endpoint format (tag {}, {} bits); Perfect Voice needs float32 or 16/24/32-bit PCM",
                tag, bits_per_sample
            ))
        }
    };
    PcmFormat::new(sample_rate, channels, kind).map_err(|err| err.to_string())
}

struct Stream {
    client: IAudioClient,
    format: PcmFormat,
    buffer_frames: u32,
}

/// Opens one endpoint in shared mode with its own mix format.
fn open_stream(endpoint: &Endpoint, side: &str) -> Result<Stream, String> {
    // SAFETY: activating the audio client for this endpoint.
    let client: IAudioClient = unsafe { endpoint.device.Activate(CLSCTX_ALL, None) }
        .map_err(|err| format!("could not open the {side} '{}': {err}", endpoint.info.name))?;
    // SAFETY: mix format is COM-allocated; freed after Initialize.
    let mix = unsafe { client.GetMixFormat() }
        .map_err(|err| format!("could not read the {side} format: {err}"))?;
    let format = parse_format(unsafe { &*mix });
    let initialized = format.and_then(|format| {
        // SAFETY: shared mode, engine default buffer duration (0).
        unsafe { client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 0, 0, mix, None) }
            .map(|()| format)
            .map_err(|err| format!("could not start the {side} stream: {err}"))
    });
    // SAFETY: balances GetMixFormat allocation.
    unsafe { CoTaskMemFree(Some(mix as *const _)) };
    let format = initialized?;
    // SAFETY: buffer size of the initialized stream.
    let buffer_frames = unsafe { client.GetBufferSize() }
        .map_err(|err| format!("could not read the {side} buffer size: {err}"))?;
    Ok(Stream {
        client,
        format,
        buffer_frames,
    })
}

fn stream_error(side: &str, err: windows::core::Error) -> String {
    if err.code().0 == DEVICE_INVALIDATED {
        format!(
            "the {side} disappeared or was disabled; routing stopped. \
             Reconnect it and run Perfect Voice again (see --list-devices)."
        )
    } else {
        format!("the {side} stream failed: {err}")
    }
}

pub fn route(options: &Options) -> Result<(), String> {
    let _com = ComGuard::new()?;
    let capture_devices = enumerate(eCapture)?;
    let render_devices = enumerate(eRender)?;

    if capture_devices.is_empty() {
        return Err(
            "no microphone found. Connect a microphone, check Windows sound settings, \
             then run Perfect Voice again (see --list-devices)."
                .to_string(),
        );
    }
    let mic_index = select_device(&infos(&capture_devices), options.mic.as_deref())
        .map_err(|err| format!("microphone selection failed: {err}"))?;
    let output_index = match select_device(&infos(&render_devices), Some(&options.output)) {
        Ok(index) => index,
        Err(err) => {
            if vb_cable_missing(&infos(&render_devices)) {
                return Err(
                    "VB-CABLE is not installed, so there is no CABLE Input to feed. \
                     Install VB-CABLE from the official VB-Audio page \
                     https://vb-audio.com/Cable/ , restart Windows, then run \
                     Perfect Voice again."
                        .to_string(),
                );
            }
            return Err(format!("output selection failed: {err}"));
        }
    };
    let mic = &capture_devices[mic_index];
    let output = &render_devices[output_index];

    let capture = open_stream(mic, "microphone")?;
    let render = open_stream(output, "output")?;
    // SAFETY: services of the initialized clients.
    let capture_client: IAudioCaptureClient = unsafe { capture.client.GetService() }
        .map_err(|err| format!("could not open microphone capture: {err}"))?;
    let render_client: IAudioRenderClient = unsafe { render.client.GetService() }
        .map_err(|err| format!("could not open output rendering: {err}"))?;

    let mut pipeline = Pipeline::new(
        capture.format.sample_rate,
        render.format.sample_rate,
        options.gain_db,
        options.bass_db,
        options.treble_db,
    )
    .map_err(|err| err.to_string())?;

    println!("{} {}", crate::NAME, crate::VERSION);
    println!("Microphone: {}", mic.info.name);
    println!(
        "Output: {} (pick CABLE Output as the microphone in Discord or your game)",
        output.info.name
    );
    println!(
        "Gain {:+.1} dB | Bass {:+.1} dB | Treble {:+.1} dB",
        options.gain_db, options.bass_db, options.treble_db
    );

    // Prefill the render buffer with silence so playback starts clean.
    // SAFETY: buffer owned by the render client until ReleaseBuffer.
    unsafe {
        let data = render_client
            .GetBuffer(render.buffer_frames)
            .map_err(|err| stream_error("output", err))?;
        std::ptr::write_bytes(
            data,
            0,
            render.buffer_frames as usize * render.format.frame_bytes(),
        );
        render_client
            .ReleaseBuffer(render.buffer_frames, BUFFER_SILENT)
            .map_err(|err| stream_error("output", err))?;
        capture
            .client
            .Start()
            .map_err(|err| stream_error("microphone", err))?;
        render
            .client
            .Start()
            .map_err(|err| stream_error("output", err))?;
        SetConsoleCtrlHandler(Some(ctrl_handler), true)
            .map_err(|err| format!("could not install the Ctrl+C handler: {err}"))?;
    }
    println!("Routing... press Ctrl+C to stop.");

    let mut last_meter = Instant::now();
    let result = routing_loop(
        &capture,
        &capture_client,
        &render,
        &render_client,
        &mut pipeline,
        &mut last_meter,
    );

    // SAFETY: stopping both streams on the way out, whatever happened.
    unsafe {
        let _ = capture.client.Stop();
        let _ = render.client.Stop();
    }
    result?;
    println!("Stopped.");
    Ok(())
}

fn routing_loop(
    capture: &Stream,
    capture_client: &IAudioCaptureClient,
    render: &Stream,
    render_client: &IAudioRenderClient,
    pipeline: &mut Pipeline,
    last_meter: &mut Instant,
) -> Result<(), String> {
    while RUNNING.load(Ordering::SeqCst) {
        // Drain every capture packet waiting.
        loop {
            // SAFETY: packet size query on the capture client.
            let packet_frames = unsafe { capture_client.GetNextPacketSize() }
                .map_err(|err| stream_error("microphone", err))?;
            if packet_frames == 0 {
                break;
            }
            let mut data: *mut u8 = std::ptr::null_mut();
            let mut frames: u32 = 0;
            let mut flags: u32 = 0;
            // SAFETY: buffer owned by the capture client until release.
            unsafe {
                capture_client
                    .GetBuffer(&mut data, &mut frames, &mut flags, None, None)
                    .map_err(|err| stream_error("microphone", err))?;
            }
            if flags & BUFFER_SILENT != 0 {
                pipeline.push_capture(&vec![0.0; frames as usize]);
            } else {
                let bytes = unsafe {
                    std::slice::from_raw_parts(data, frames as usize * capture.format.frame_bytes())
                };
                let mono = decode_to_mono(bytes, &capture.format)
                    .map_err(|err| format!("microphone format error: {err}"))?;
                pipeline.push_capture(&mono);
            }
            // SAFETY: releasing the packet read above.
            unsafe { capture_client.ReleaseBuffer(frames) }
                .map_err(|err| stream_error("microphone", err))?;
        }

        // Fill whatever render space is free.
        // SAFETY: padding query on the render client.
        let padding = unsafe { render.client.GetCurrentPadding() }
            .map_err(|err| stream_error("output", err))?;
        let available = render.buffer_frames.saturating_sub(padding);
        if available > 0 {
            let samples = pipeline.fill_render(available as usize);
            // SAFETY: buffer owned by the render client until release.
            unsafe {
                let data = render_client
                    .GetBuffer(available)
                    .map_err(|err| stream_error("output", err))?;
                let out = std::slice::from_raw_parts_mut(
                    data,
                    available as usize * render.format.frame_bytes(),
                );
                encode_from_mono(&samples, &render.format, out);
                render_client
                    .ReleaseBuffer(available, 0)
                    .map_err(|err| stream_error("output", err))?;
            }
        }

        if last_meter.elapsed() >= Duration::from_secs(1) {
            let (input_db, output_db) = pipeline.take_peaks_db();
            println!("input peak {input_db:6.1} dBFS | output peak {output_db:6.1} dBFS");
            *last_meter = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    Ok(())
}
