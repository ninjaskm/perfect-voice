use super::*;

const SINGLE_INSTANCE_MUTEX: &str = r"Local\PerfectVoice.SingleInstance.v1";
const SHOW_PANEL_EVENT: &str = r"Local\PerfectVoice.ShowPanel.v1";

pub(super) fn wide_null(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Keeps the named mutex and show-panel event alive for exactly
/// as long as this process is the one running instance.
pub(super) struct SingleInstance {
    pub(super) mutex: usize,
    pub(super) show_event: usize,
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        // SAFETY: both handles came from CreateMutexW/CreateEventW
        // in claim_single_instance and are closed only here.
        unsafe {
            let _ = CloseHandle(HANDLE(self.show_event as *mut core::ffi::c_void));
            let _ = CloseHandle(HANDLE(self.mutex as *mut core::ffi::c_void));
        }
    }
}

/// Claims the single GUI instance. `Ok(None)` means another
/// instance already owns the tray and this launch only asked it
/// to show its panel, so this process must exit quietly.
pub(super) fn claim_single_instance() -> Result<Option<SingleInstance>, String> {
    let mutex_name = wide_null(SINGLE_INSTANCE_MUTEX);
    // SAFETY: mutex_name is null-terminated and lives for the call.
    let mutex = unsafe { CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())) }
        .map_err(|err| format!("could not claim the single Perfect Voice instance: {err}"))?;
    // SAFETY: reading this thread's last-error right after the call.
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        // SAFETY: mutex is a valid handle from CreateMutexW.
        unsafe {
            let _ = CloseHandle(mutex);
        }
        signal_existing_instance();
        return Ok(None);
    }
    let event_name = wide_null(SHOW_PANEL_EVENT);
    // SAFETY: event_name is null-terminated and lives for the call.
    // Auto-reset, initially unsignaled: one signal, one showing.
    let show_event = match unsafe { CreateEventW(None, false, false, PCWSTR(event_name.as_ptr())) }
    {
        Ok(event) => event,
        Err(err) => {
            // SAFETY: mutex is a valid handle from CreateMutexW.
            unsafe {
                let _ = CloseHandle(mutex);
            }
            return Err(format!(
                "could not create the Perfect Voice show-panel signal: {err}"
            ));
        }
    };
    Ok(Some(SingleInstance {
        mutex: mutex.0 as usize,
        show_event: show_event.0 as usize,
    }))
}

/// Second launch: wake the running panel instead of opening a
/// duplicate. Retries briefly because the first instance may
/// have claimed the mutex a moment before creating the event.
pub(super) fn signal_existing_instance() {
    let event_name = wide_null(SHOW_PANEL_EVENT);
    for _ in 0..20 {
        // SAFETY: event_name is null-terminated and lives for the call.
        if let Ok(event) =
            unsafe { OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(event_name.as_ptr())) }
        {
            // SAFETY: event is a valid handle from OpenEventW.
            unsafe {
                let _ = SetEvent(event);
                let _ = CloseHandle(event);
            }
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}
