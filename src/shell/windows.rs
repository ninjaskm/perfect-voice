//! WASAPI capture/render engine (Windows only).
//!
//! Thin COM layer: enumerate endpoints, open the chosen microphone,
//! the speaker/headphone reference in loopback mode and the CABLE
//! Input render device in shared mode with their own mix formats,
//! and move samples through the pure `Pipeline` on a dedicated
//! audio thread. Live controls and meters cross through
//! `SharedState` atomics, so the panel and the console share the
//! same engine. See SPEC-002 and SPEC-003.

use super::cli::Options;
use super::convert::{decode_to_mono, encode_from_mono, PcmFormat, SampleKind};
use super::device::{com_init_action, select_device, vb_cable_missing, ComInitAction, DeviceInfo};
use super::pipeline::Pipeline;
use super::settings::AppSettings;
use super::shared::{LiveSettings, SharedState};
use super::watchdog::{Levels, Recovery, RefreshReason, Supervisor};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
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
/// AUDCLNT_STREAMFLAGS_LOOPBACK: capture what a render endpoint plays.
const STREAM_LOOPBACK: u32 = 0x0002_0000;
/// AUDCLNT_E_DEVICE_INVALIDATED: endpoint unplugged or disabled.
const DEVICE_INVALIDATED: i32 = 0x8889_0004u32 as i32;

static CONSOLE_RUNNING: AtomicBool = AtomicBool::new(true);

unsafe extern "system" fn ctrl_handler(_event: u32) -> BOOL {
    CONSOLE_RUNNING.store(false, Ordering::SeqCst);
    BOOL(1)
}

/// Keeps COM usable for the scope and releases it on drop.
///
/// The GUI toolkit initializes COM as STA on the panel thread before
/// our code runs, so asking that thread for MTA fails with
/// RPC_E_CHANGED_MODE (seen on the author's screen, 2026-12-13).
/// That mode is still usable; it just must not be balanced with
/// CoUninitialize, because the initialization is not ours.
struct ComGuard {
    borrowed: bool,
}

impl ComGuard {
    fn new() -> Result<Self, String> {
        // SAFETY: standard COM initialization for this thread.
        let hresult = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        match com_init_action(hresult.0) {
            ComInitAction::Balanced => Ok(Self { borrowed: false }),
            ComInitAction::Borrowed => Ok(Self { borrowed: true }),
            ComInitAction::Failed => Err(format!(
                "could not initialize Windows audio (COM): error 0x{:08X}",
                hresult.0 as u32
            )),
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if !self.borrowed {
            // SAFETY: balances our own CoInitializeEx in ComGuard::new.
            unsafe { CoUninitialize() };
        }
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

/// Reduces a WAVEFORMATEX mix format to the pure conversion format.
fn parse_format(format: &WAVEFORMATEX) -> Result<PcmFormat, String> {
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
/// `loopback` captures what a render endpoint is playing.
fn open_stream(endpoint: &Endpoint, side: &str, loopback: bool) -> Result<Stream, String> {
    // SAFETY: activating the audio client for this endpoint.
    let client: IAudioClient = unsafe { endpoint.device.Activate(CLSCTX_ALL, None) }
        .map_err(|err| format!("could not open the {side} '{}': {err}", endpoint.info.name))?;
    // SAFETY: mix format is COM-allocated; freed after Initialize.
    let mix = unsafe { client.GetMixFormat() }
        .map_err(|err| format!("could not read the {side} format: {err}"))?;
    let flags = if loopback { STREAM_LOOPBACK } else { 0 };
    let format = parse_format(unsafe { &*mix });
    let initialized = format.and_then(|format| {
        // SAFETY: shared mode, engine default buffer duration (0).
        unsafe { client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 0, 0, mix, None) }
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
             Reconnect it and start Perfect Voice again."
        )
    } else {
        format!("the {side} stream failed: {err}")
    }
}

/// Which endpoints the engine opens, by full name or name part.
#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub mic: Option<String>,
    pub reference: Option<String>,
    pub output: String,
}

/// Handle to the running audio thread. Dropping or stopping it
/// ends routing cleanly.
pub struct EngineHandle {
    stop: Arc<AtomicBool>,
    join: Option<std::thread::JoinHandle<Result<(), String>>>,
    pub mic_name: String,
    pub reference_name: String,
    pub output_name: String,
}

impl EngineHandle {
    pub fn stop(mut self) -> Result<(), String> {
        self.stop.store(true, Ordering::SeqCst);
        match self.join.take() {
            Some(join) => join
                .join()
                .map_err(|_| "the audio thread stopped unexpectedly".to_string())?,
            None => Ok(()),
        }
    }

    /// True while the audio thread is still alive.
    pub fn is_alive(&self) -> bool {
        self.join.as_ref().is_some_and(|join| !join.is_finished())
    }

    /// Waits for the thread after it ended on its own (device error).
    pub fn finish(mut self) -> Result<(), String> {
        match self.join.take() {
            Some(join) => join
                .join()
                .map_err(|_| "the audio thread stopped unexpectedly".to_string())?,
            None => Ok(()),
        }
    }
}

impl Drop for EngineHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Starts routing on a dedicated thread. Startup failures (missing
/// VB-CABLE, unknown device, stream open) return synchronously so
/// the panel can show them; mid-stream failures end the thread and
/// surface through `finish`.
pub fn start_engine(
    config: EngineConfig,
    shared: Arc<SharedState>,
) -> Result<EngineHandle, String> {
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(String, String, String), String>>();
    let join = std::thread::spawn(move || engine_thread(config, shared, thread_stop, ready_tx));
    match ready_rx.recv() {
        Ok(Ok((mic_name, reference_name, output_name))) => Ok(EngineHandle {
            stop,
            join: Some(join),
            mic_name,
            reference_name,
            output_name,
        }),
        Ok(Err(message)) => {
            let _ = join.join();
            Err(message)
        }
        Err(_) => {
            let _ = join.join();
            Err("the audio thread stopped during startup".to_string())
        }
    }
}

fn engine_thread(
    config: EngineConfig,
    shared: Arc<SharedState>,
    stop: Arc<AtomicBool>,
    ready: mpsc::Sender<Result<(String, String, String), String>>,
) -> Result<(), String> {
    // COM stays initialized on this thread for the whole run,
    // across every refresh; the guard is balanced on the way out.
    let _com = match ComGuard::new() {
        Ok(guard) => guard,
        Err(message) => {
            let _ = ready.send(Err(message.clone()));
            return Err(message);
        }
    };
    let started = Instant::now();
    let now = |started: Instant| started.elapsed().as_secs_f64();
    let mut supervisor = Supervisor::new(now(started));
    let mut first_start = true;
    loop {
        let mut streams = match open_engine_streams(&config) {
            Ok(streams) => streams,
            Err(message) => {
                if first_start {
                    let _ = ready.send(Err(message.clone()));
                    return Err(message);
                }
                // A refresh/recovery reopen failed: retry with
                // backoff, but never loop forever.
                match supervisor.engine_died(now(started)) {
                    Recovery::RetryAfter(delay) => {
                        if !sleep_unless_stopped(&stop, delay) {
                            return Ok(());
                        }
                        continue;
                    }
                    Recovery::GiveUp => {
                        return Err(format!(
                            "audio recovery failed after several attempts: {message}"
                        ));
                    }
                }
            }
        };
        if first_start {
            let _ = ready.send(Ok((
                streams.mic_name.clone(),
                streams.reference_name.clone(),
                streams.output_name.clone(),
            )));
            first_start = false;
        }
        shared.set_running(true);
        let result = routing_loop(&mut streams, &shared, &stop, &mut supervisor, started);
        shared.set_running(false);
        stop_streams(&streams);
        drop(streams);
        match result {
            Ok(LoopOutcome::Stopped) => return Ok(()),
            Ok(LoopOutcome::Refresh(reason)) => {
                // Clean restart: fresh streams and a fresh pipeline
                // reset every adaptive state (NLMS, suppressor,
                // RNNoise, gate, queues) while the panel settings
                // reapply from SharedState on the first frame.
                supervisor.note_refresh(now(started));
                shared.note_refresh(reason);
                if stop.load(Ordering::SeqCst) {
                    return Ok(());
                }
            }
            Err(message) => {
                if stop.load(Ordering::SeqCst) {
                    return Ok(());
                }
                match supervisor.engine_died(now(started)) {
                    Recovery::RetryAfter(delay) => {
                        supervisor.note_refresh(now(started));
                        shared.note_refresh(RefreshReason::EngineDied);
                        if !sleep_unless_stopped(&stop, delay) {
                            return Ok(());
                        }
                    }
                    Recovery::GiveUp => {
                        return Err(format!(
                            "audio recovery failed after several attempts: {message}"
                        ));
                    }
                }
            }
        }
    }
}

/// Sleeps in small steps so Stop stays responsive during backoff.
/// Returns false when a stop was requested.
fn sleep_unless_stopped(stop: &AtomicBool, seconds: f64) -> bool {
    let deadline = Instant::now() + Duration::from_secs_f64(seconds);
    while Instant::now() < deadline {
        if stop.load(Ordering::SeqCst) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    !stop.load(Ordering::SeqCst)
}

fn stop_streams(streams: &EngineStreams) {
    // SAFETY: stopping every stream on the way out.
    unsafe {
        let _ = streams.capture.client.Stop();
        let _ = streams.reference.client.Stop();
        let _ = streams.render.client.Stop();
    }
}

enum LoopOutcome {
    Stopped,
    Refresh(RefreshReason),
}

struct EngineStreams {
    capture: Stream,
    capture_client: IAudioCaptureClient,
    reference: Stream,
    reference_client: IAudioCaptureClient,
    render: Stream,
    render_client: IAudioRenderClient,
    pipeline: Pipeline,
    mic_name: String,
    reference_name: String,
    output_name: String,
}

fn open_engine_streams(config: &EngineConfig) -> Result<EngineStreams, String> {
    let capture_devices = enumerate(eCapture)?;
    let render_devices = enumerate(eRender)?;
    if capture_devices.is_empty() {
        return Err(
            "no microphone found. Connect a microphone, check Windows sound settings, \
             then start Perfect Voice again."
                .to_string(),
        );
    }
    let mic_index = select_device(&infos(&capture_devices), config.mic.as_deref())
        .map_err(|err| format!("microphone selection failed: {err}"))?;
    let output_index = match select_device(&infos(&render_devices), Some(&config.output)) {
        Ok(index) => index,
        Err(err) => {
            if vb_cable_missing(&infos(&render_devices)) {
                return Err(
                    "VB-CABLE is not installed, so there is no CABLE Input to feed. \
                     Install VB-CABLE from the official VB-Audio page \
                     https://vb-audio.com/Cable/ , restart Windows, then start \
                     Perfect Voice again."
                        .to_string(),
                );
            }
            return Err(format!("output selection failed: {err}"));
        }
    };
    // Reference defaults to the Windows default output, but never to
    // the cable itself: loopback of CABLE Input would feed back.
    let reference_index = match &config.reference {
        Some(name) => select_device(&infos(&render_devices), Some(name))
            .map_err(|err| format!("reference selection failed: {err}"))?,
        None => render_devices
            .iter()
            .position(|d| d.info.is_default && !d.info.name.to_lowercase().contains("cable"))
            .or_else(|| {
                render_devices
                    .iter()
                    .position(|d| !d.info.name.to_lowercase().contains("cable"))
            })
            .ok_or_else(|| {
                "no speaker/headphone output found for the echo reference".to_string()
            })?,
    };
    let mic = &capture_devices[mic_index];
    let output = &render_devices[output_index];
    let reference = &render_devices[reference_index];

    let capture = open_stream(mic, "microphone", false)?;
    let reference_stream = open_stream(reference, "reference output", true)?;
    let render = open_stream(output, "output", false)?;
    // SAFETY: services of the initialized clients.
    let capture_client: IAudioCaptureClient = unsafe { capture.client.GetService() }
        .map_err(|err| format!("could not open microphone capture: {err}"))?;
    let reference_client: IAudioCaptureClient = unsafe { reference_stream.client.GetService() }
        .map_err(|err| format!("could not open reference loopback: {err}"))?;
    let render_client: IAudioRenderClient = unsafe { render.client.GetService() }
        .map_err(|err| format!("could not open output rendering: {err}"))?;

    let pipeline = Pipeline::new(
        capture.format.sample_rate,
        render.format.sample_rate,
        reference_stream.format.sample_rate,
        // Placeholder live values; the loop applies SharedState on
        // the first frame before any audio is processed.
        LiveSettings {
            gain_db: 0.0,
            bass_db: 0.0,
            treble_db: 0.0,
            echo_enabled: false,
            echo_mode: crate::dsp::EchoMode::Speakers,
            remove_speaker_audio: false,
            voice_over_speakers: false,
            noise_enabled: false,
            noise_strength: 0.8,
        },
    )
    .map_err(|err| err.to_string())?;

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
        reference_stream
            .client
            .Start()
            .map_err(|err| stream_error("reference output", err))?;
        render
            .client
            .Start()
            .map_err(|err| stream_error("output", err))?;
    }

    Ok(EngineStreams {
        capture,
        capture_client,
        reference: reference_stream,
        reference_client,
        render,
        render_client,
        pipeline,
        mic_name: mic.info.name.clone(),
        reference_name: reference.info.name.clone(),
        output_name: output.info.name.clone(),
    })
}

/// Drains every waiting capture packet of one stream into the sink.
fn drain_capture(
    stream: &Stream,
    client: &IAudioCaptureClient,
    side: &str,
    mut sink: impl FnMut(&[f32]),
) -> Result<(), String> {
    loop {
        // SAFETY: packet size query on the capture client.
        let packet_frames =
            unsafe { client.GetNextPacketSize() }.map_err(|err| stream_error(side, err))?;
        if packet_frames == 0 {
            return Ok(());
        }
        let mut data: *mut u8 = std::ptr::null_mut();
        let mut frames: u32 = 0;
        let mut flags: u32 = 0;
        // SAFETY: buffer owned by the capture client until release.
        unsafe {
            client
                .GetBuffer(&mut data, &mut frames, &mut flags, None, None)
                .map_err(|err| stream_error(side, err))?;
        }
        if flags & BUFFER_SILENT != 0 {
            sink(&vec![0.0; frames as usize]);
        } else {
            let bytes = unsafe {
                std::slice::from_raw_parts(data, frames as usize * stream.format.frame_bytes())
            };
            let mono = decode_to_mono(bytes, &stream.format)
                .map_err(|err| format!("{side} format error: {err}"))?;
            sink(&mono);
        }
        // SAFETY: releasing the packet read above.
        unsafe { client.ReleaseBuffer(frames) }.map_err(|err| stream_error(side, err))?;
    }
}

fn routing_loop(
    streams: &mut EngineStreams,
    shared: &SharedState,
    stop: &AtomicBool,
    supervisor: &mut Supervisor,
    started: Instant,
) -> Result<LoopOutcome, String> {
    let mut last_meter = Instant::now();
    while !stop.load(Ordering::SeqCst) {
        // Live panel controls apply every loop, heard within a frame.
        let live = shared.live();
        let _ = streams.pipeline.set_live(live);
        if shared.take_refresh_request() {
            return Ok(LoopOutcome::Refresh(RefreshReason::Manual));
        }
        drain_capture(
            &streams.reference,
            &streams.reference_client,
            "reference output",
            |mono| streams.pipeline.push_reference(mono),
        )?;
        drain_capture(
            &streams.capture,
            &streams.capture_client,
            "microphone",
            |mono| streams.pipeline.push_capture(mono),
        )?;

        // Fill whatever render space is free.
        // SAFETY: padding query on the render client.
        let padding = unsafe { streams.render.client.GetCurrentPadding() }
            .map_err(|err| stream_error("output", err))?;
        let available = streams.render.buffer_frames.saturating_sub(padding);
        if available > 0 {
            let samples = streams.pipeline.fill_render(available as usize);
            // SAFETY: buffer owned by the render client until release.
            unsafe {
                let data = streams
                    .render_client
                    .GetBuffer(available)
                    .map_err(|err| stream_error("output", err))?;
                let out = std::slice::from_raw_parts_mut(
                    data,
                    available as usize * streams.render.format.frame_bytes(),
                );
                encode_from_mono(&samples, &streams.render.format, out);
                streams
                    .render_client
                    .ReleaseBuffer(available, 0)
                    .map_err(|err| stream_error("output", err))?;
            }
        }

        if last_meter.elapsed() >= Duration::from_millis(100) {
            let (input_db, output_db, reference_db, suppressor_gain) =
                streams.pipeline.take_levels();
            shared.publish_levels(input_db, output_db, reference_db, suppressor_gain);
            // The supervisor lives here, on the audio thread, so
            // the 5-minute refresh and the watchdog keep working
            // while the panel is hidden in the tray.
            let now = started.elapsed().as_secs_f64();
            let auto_refresh = shared.auto_refresh();
            shared.publish_refresh_status(
                supervisor.seconds_until_refresh(now, true, auto_refresh),
                supervisor.seconds_since_refresh(now),
            );
            let levels = Levels {
                input_db,
                output_db,
                reference_db,
                suppressor_gain,
                gain_db: live.gain_db,
                remove_speaker_audio: live.remove_speaker_audio,
            };
            if let Some(reason) = supervisor.tick(now, true, auto_refresh, levels) {
                return Ok(LoopOutcome::Refresh(reason));
            }
            last_meter = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    Ok(LoopOutcome::Stopped)
}

/// Console routing (SPEC-002 behavior) on top of the same engine.
pub fn route(options: &Options) -> Result<(), String> {
    let settings = AppSettings {
        gain_db: options.gain_db,
        bass_db: options.bass_db,
        treble_db: options.treble_db,
        echo_enabled: options.echo_enabled,
        remove_speaker_audio: options.remove_speaker_audio,
        noise_enabled: options.noise_enabled,
        ..AppSettings::default()
    };
    let shared = Arc::new(SharedState::new(&settings));
    let engine = start_engine(
        EngineConfig {
            mic: options.mic.clone(),
            reference: options.reference.clone(),
            output: options.output.clone(),
        },
        Arc::clone(&shared),
    )?;
    println!("{} {}", crate::NAME, crate::VERSION);
    println!("Microphone: {}", engine.mic_name);
    println!("Reference: {}", engine.reference_name);
    println!(
        "Output: {} (pick CABLE Output as the microphone in Discord or your game)",
        engine.output_name
    );
    println!(
        "Gain {:+.1} dB | Bass {:+.1} dB | Treble {:+.1} dB | Echo {} | Noise {}",
        options.gain_db,
        options.bass_db,
        options.treble_db,
        if options.echo_enabled { "on" } else { "off" },
        if options.noise_enabled { "on" } else { "off" },
    );
    CONSOLE_RUNNING.store(true, Ordering::SeqCst);
    // SAFETY: installing the Ctrl+C handler for this process.
    unsafe { SetConsoleCtrlHandler(Some(ctrl_handler), true) }
        .map_err(|err| format!("could not install the Ctrl+C handler: {err}"))?;
    println!("Routing... press Ctrl+C to stop.");
    let mut last_meter = Instant::now();
    while CONSOLE_RUNNING.load(Ordering::SeqCst) && engine.is_alive() {
        if last_meter.elapsed() >= Duration::from_secs(1) {
            let (input_db, output_db) = shared.peaks();
            println!("input peak {input_db:6.1} dBFS | output peak {output_db:6.1} dBFS");
            last_meter = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    if engine.is_alive() {
        engine.stop()?;
    } else {
        engine.finish()?;
    }
    println!("Stopped.");
    Ok(())
}

/// Settings file location: %APPDATA%\PerfectVoice\settings.txt.
pub fn settings_path() -> Result<PathBuf, String> {
    let appdata = std::env::var_os("APPDATA")
        .ok_or_else(|| "APPDATA is not set; cannot locate the settings folder".to_string())?;
    Ok(PathBuf::from(appdata)
        .join("PerfectVoice")
        .join("settings.txt"))
}

/// Loads saved settings. Missing file means first run (defaults);
/// a corrupt file is an error the panel shows, never silent.
pub fn load_settings() -> Result<AppSettings, String> {
    let path = settings_path()?;
    match std::fs::read_to_string(&path) {
        Ok(text) => AppSettings::from_text(&text)
            .map_err(|err| format!("saved settings are invalid ({err}); using defaults")),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(AppSettings::default()),
        Err(err) => Err(format!("could not read saved settings: {err}")),
    }
}

pub fn save_settings(settings: &AppSettings) -> Result<(), String> {
    settings
        .validate()
        .map_err(|err| format!("refusing to save invalid settings: {err}"))?;
    let path = settings_path()?;
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)
            .map_err(|err| format!("could not create the settings folder: {err}"))?;
    }
    std::fs::write(&path, settings.to_text())
        .map_err(|err| format!("could not save settings: {err}"))
}

/// Enables or disables start-with-Windows through the per-user Run
/// registry key. The boot launch passes --tray: no window, only
/// the tray icon, routing already running. Off by default
/// (PENDENCIAS.md P5.1.a open).
pub fn set_start_with_windows(enabled: bool) -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|err| format!("could not locate the Perfect Voice executable: {err}"))?;
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    let mut command = std::process::Command::new("reg");
    if enabled {
        command.args([
            "add",
            key,
            "/v",
            "PerfectVoice",
            "/t",
            "REG_SZ",
            "/d",
            &format!("\"{}\" --tray", exe.display()),
            "/f",
        ]);
    } else {
        command.args(["delete", key, "/v", "PerfectVoice", "/f"]);
    }
    let output = command
        .output()
        .map_err(|err| format!("could not update start-with-Windows: {err}"))?;
    // Deleting a value that does not exist is already the goal state.
    if output.status.success() || !enabled {
        Ok(())
    } else {
        Err(format!(
            "could not update start-with-Windows: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}
