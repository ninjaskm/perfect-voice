use super::*;

/// Reduces a WAVEFORMATEX mix format to the pure conversion format.
pub(super) fn parse_format(format: &WAVEFORMATEX) -> Result<PcmFormat, String> {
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

pub(super) struct Stream {
    pub(super) client: IAudioClient,
    pub(super) format: PcmFormat,
    pub(super) buffer_frames: u32,
}

/// Opens one endpoint in shared mode with its own mix format.
/// `loopback` captures what a render endpoint is playing.
pub(super) fn open_stream(
    endpoint: &Endpoint,
    side: &str,
    loopback: bool,
) -> Result<Stream, String> {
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

pub(super) fn stream_error(side: &str, err: windows::core::Error) -> String {
    if err.code().0 == DEVICE_INVALIDATED {
        format!(
            "the {side} disappeared or was disabled; routing stopped. \
             Reconnect it and start Perfect Voice again."
        )
    } else {
        format!("the {side} stream failed: {err}")
    }
}
