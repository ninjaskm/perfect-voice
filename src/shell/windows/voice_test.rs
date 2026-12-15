use super::*;

pub(super) enum VoiceTest {
    Idle,
    Recording { until: Instant },
    Playing { samples: Vec<f32>, position: usize },
}

/// Resamples a 48 kHz recording to the playback endpoint rate,
/// prefills silence and starts the playback stream.
pub(super) fn start_voice_test_playback(
    streams: &EngineStreams,
    recorded: &[f32],
) -> Result<Vec<f32>, String> {
    let rate = streams.playback.format.sample_rate;
    let mut resampler = Resampler::new(CONTRACT_RATE, rate)
        .map_err(|err| format!("voice test playback format error: {err}"))?;
    let mut samples = Vec::new();
    resampler.process(recorded, &mut samples);
    // Flush the resampler lookahead with a tail of silence.
    resampler.process(&vec![0.0; 480], &mut samples);
    // SAFETY: buffer owned by the render client until release.
    unsafe {
        let data = streams
            .playback_client
            .GetBuffer(streams.playback.buffer_frames)
            .map_err(|err| stream_error("voice test playback", err))?;
        std::ptr::write_bytes(
            data,
            0,
            streams.playback.buffer_frames as usize * streams.playback.format.frame_bytes(),
        );
        streams
            .playback_client
            .ReleaseBuffer(streams.playback.buffer_frames, BUFFER_SILENT)
            .map_err(|err| stream_error("voice test playback", err))?;
        streams
            .playback
            .client
            .Start()
            .map_err(|err| stream_error("voice test playback", err))?;
    }
    Ok(samples)
}

pub(super) fn stop_voice_test_playback(streams: &EngineStreams) {
    // SAFETY: stopping our own playback client; failure only
    // means it was already stopped.
    let _ = unsafe { streams.playback.client.Stop() };
    let _ = unsafe { streams.playback.client.Reset() };
}
