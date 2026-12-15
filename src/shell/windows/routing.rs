use super::*;

/// Drains every waiting capture packet of one stream into the sink.
pub(super) fn drain_capture(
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

/// Voice-test state on the audio thread. Recording taps the
/// processed output; playback plays it through the speakers with
/// the microphone muted inside the app, so there is no acoustic
/// feedback loop and the author hears what his friend hears.
pub(super) fn routing_loop(
    streams: &mut EngineStreams,
    shared: &SharedState,
    stop: &AtomicBool,
    supervisor: &mut Supervisor,
    started: Instant,
) -> Result<LoopOutcome, String> {
    let mut last_meter = Instant::now();
    let mut voice_test = VoiceTest::Idle;
    shared.publish_voice_test(VoiceTestPhase::Idle, 0.0);
    while !stop.load(Ordering::SeqCst) {
        // Live panel controls apply every loop, heard within a frame.
        let live = shared.live();
        let _ = streams.pipeline.set_live(live);
        // Voice test state machine. A refresh never interrupts
        // it: the test is short and the author is listening.
        if shared.take_voice_test_cancel() {
            match voice_test {
                VoiceTest::Recording { .. } => streams.pipeline.cancel_voice_test_recording(),
                VoiceTest::Playing { .. } => stop_voice_test_playback(streams),
                VoiceTest::Idle => {}
            }
            voice_test = VoiceTest::Idle;
            shared.publish_voice_test(VoiceTestPhase::Idle, 0.0);
        }
        if matches!(voice_test, VoiceTest::Idle) && shared.take_voice_test_request() {
            streams.pipeline.start_voice_test_recording();
            voice_test = VoiceTest::Recording {
                until: Instant::now() + Duration::from_secs_f32(VOICE_TEST_SECONDS),
            };
            shared.publish_voice_test(VoiceTestPhase::Recording, VOICE_TEST_SECONDS);
        }
        if let VoiceTest::Recording { until } = voice_test {
            let left = until
                .saturating_duration_since(Instant::now())
                .as_secs_f32();
            shared.publish_voice_test(VoiceTestPhase::Recording, left);
            if left <= 0.0 || streams.pipeline.voice_test_recording_full() {
                let recorded = streams.pipeline.take_voice_test_recording();
                match start_voice_test_playback(streams, &recorded) {
                    Ok(samples) => {
                        voice_test = VoiceTest::Playing {
                            samples,
                            position: 0,
                        };
                        shared.publish_voice_test(VoiceTestPhase::Playing, VOICE_TEST_SECONDS);
                    }
                    Err(_) => {
                        voice_test = VoiceTest::Idle;
                        shared.publish_voice_test(VoiceTestPhase::Idle, 0.0);
                    }
                }
            }
        }
        let test_playing = matches!(voice_test, VoiceTest::Playing { .. });
        let test_active = !matches!(voice_test, VoiceTest::Idle);
        if !test_active && shared.take_refresh_request() {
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
            |mono| {
                if test_playing {
                    // Microphone muted inside the app during
                    // playback: the speakers play the recording,
                    // and none of it re-enters the chain. This is
                    // what kills the feedback loop.
                    streams.pipeline.push_capture(&vec![0.0; mono.len()]);
                } else {
                    streams.pipeline.push_capture(mono);
                }
            },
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

        if let VoiceTest::Playing { samples, position } = &mut voice_test {
            let rate = streams.playback.format.sample_rate as f32;
            let left = samples.len().saturating_sub(*position) as f32 / rate;
            shared.publish_voice_test(VoiceTestPhase::Playing, left);
            // SAFETY: padding query on the playback client.
            let padding = unsafe { streams.playback.client.GetCurrentPadding() }
                .map_err(|err| stream_error("voice test playback", err))?;
            let available = streams.playback.buffer_frames.saturating_sub(padding);
            if available > 0 {
                let mut chunk = vec![0.0f32; available as usize];
                // Position runs past the end while the endpoint
                // drains; saturating math keeps that from
                // underflowing (the panic that killed the audio
                // thread at the end of playback, 2026-12-15).
                let take = samples
                    .len()
                    .saturating_sub(*position)
                    .min(available as usize);
                if take > 0 {
                    chunk[..take].copy_from_slice(&samples[*position..*position + take]);
                }
                *position += available as usize;
                // SAFETY: buffer owned by the render client until release.
                unsafe {
                    let data = streams
                        .playback_client
                        .GetBuffer(available)
                        .map_err(|err| stream_error("voice test playback", err))?;
                    let out = std::slice::from_raw_parts_mut(
                        data,
                        available as usize * streams.playback.format.frame_bytes(),
                    );
                    encode_from_mono(&chunk, &streams.playback.format, out);
                    streams
                        .playback_client
                        .ReleaseBuffer(available, 0)
                        .map_err(|err| stream_error("voice test playback", err))?;
                }
            }
            // Done once every sample plus one buffer of drain
            // time has been handed to the endpoint.
            if *position >= samples.len() + streams.playback.buffer_frames as usize {
                stop_voice_test_playback(streams);
                voice_test = VoiceTest::Idle;
                shared.publish_voice_test(VoiceTestPhase::Idle, 0.0);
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
            if !test_active {
                if let Some(reason) = supervisor.tick(now, true, auto_refresh, levels) {
                    return Ok(LoopOutcome::Refresh(reason));
                }
            }
            last_meter = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    Ok(LoopOutcome::Stopped)
}
