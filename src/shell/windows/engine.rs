use super::*;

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

pub(super) fn engine_thread(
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
pub(super) fn sleep_unless_stopped(stop: &AtomicBool, seconds: f64) -> bool {
    let deadline = Instant::now() + Duration::from_secs_f64(seconds);
    while Instant::now() < deadline {
        if stop.load(Ordering::SeqCst) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    !stop.load(Ordering::SeqCst)
}

pub(super) fn stop_streams(streams: &EngineStreams) {
    // SAFETY: stopping every stream on the way out.
    unsafe {
        let _ = streams.capture.client.Stop();
        let _ = streams.reference.client.Stop();
        let _ = streams.render.client.Stop();
    }
}

pub(super) enum LoopOutcome {
    Stopped,
    Refresh(RefreshReason),
}

pub(super) struct EngineStreams {
    pub(super) capture: Stream,
    pub(super) capture_client: IAudioCaptureClient,
    pub(super) reference: Stream,
    pub(super) reference_client: IAudioCaptureClient,
    pub(super) render: Stream,
    pub(super) render_client: IAudioRenderClient,
    /// Voice-test playback to the speakers/headphones endpoint.
    /// Opened with the engine, started only during playback.
    pub(super) playback: Stream,
    pub(super) playback_client: IAudioRenderClient,
    pub(super) pipeline: Pipeline,
    pub(super) mic_name: String,
    pub(super) reference_name: String,
    pub(super) output_name: String,
}

pub(super) fn open_engine_streams(config: &EngineConfig) -> Result<EngineStreams, String> {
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
    // Second client on the same speakers endpoint, render mode,
    // for voice-test playback. It stays stopped outside the test.
    let playback = open_stream(reference, "voice test playback", false)?;
    // SAFETY: services of the initialized clients.
    let capture_client: IAudioCaptureClient = unsafe { capture.client.GetService() }
        .map_err(|err| format!("could not open microphone capture: {err}"))?;
    let reference_client: IAudioCaptureClient = unsafe { reference_stream.client.GetService() }
        .map_err(|err| format!("could not open reference loopback: {err}"))?;
    let render_client: IAudioRenderClient = unsafe { render.client.GetService() }
        .map_err(|err| format!("could not open output rendering: {err}"))?;
    let playback_client: IAudioRenderClient = unsafe { playback.client.GetService() }
        .map_err(|err| format!("could not open voice test playback: {err}"))?;

    let pipeline = Pipeline::new(
        capture.format.sample_rate,
        render.format.sample_rate,
        reference_stream.format.sample_rate,
        // Placeholder live values; the loop applies SharedState on
        // the first frame before any audio is processed.
        LiveSettings::default(),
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
        playback,
        playback_client,
        pipeline,
        mic_name: mic.info.name.clone(),
        reference_name: reference.info.name.clone(),
        output_name: output.info.name.clone(),
    })
}
