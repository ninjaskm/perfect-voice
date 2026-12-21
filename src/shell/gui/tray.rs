use super::*;
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, FindWindowW, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
};

pub(super) fn show_panel(ctx: &egui::Context) {
    // Show the window directly with Win32 first. While the panel
    // is hidden in the tray, eframe runs no frame for it, so a
    // ViewportCommand::Visible(true) sent from this thread is
    // queued for a frame that never comes and Open did nothing
    // (author, 2026-12-21: right-click menu opened, Exit closed
    // through the failsafe, Open never showed the panel). Once
    // the window is visible again frames resume, and the egui
    // commands below keep its own state in sync.
    let title: Vec<u16> = "Perfect Voice"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: title is null-terminated and lives for the call;
    // the returned handle is only used while it is valid here.
    if let Ok(hwnd) = unsafe { FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())) } {
        // SAFETY: hwnd came from FindWindowW for our own panel.
        unsafe {
            let cmd = if IsIconic(hwnd).as_bool() {
                SW_RESTORE
            } else {
                SW_SHOW
            };
            let _ = ShowWindow(hwnd, cmd);
            // The tray click was the last input event, which is
            // what lets this process set the foreground window
            // (Microsoft Learn, SetForegroundWindow restrictions).
            let _ = SetForegroundWindow(hwnd);
            let _ = BringWindowToTop(hwnd);
        }
    }
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    ctx.request_repaint();
}

/// Tray events are handled on their own thread, never in the
/// panel update loop: a window hidden in the tray may not run
/// that loop, which is exactly when Open and Exit are used.
pub(super) fn spawn_tray_listener(
    ctx: egui::Context,
    open_id: MenuId,
    exit_id: MenuId,
    shared: Arc<SharedState>,
) {
    std::thread::spawn(move || loop {
        match MenuEvent::receiver().recv_timeout(Duration::from_millis(100)) {
            Ok(event) if event.id == open_id => show_panel(&ctx),
            Ok(event) if event.id == exit_id => {
                shared.request_quit();
                // Show first so the close is processed even from
                // the hidden state, then close for real: the
                // quit flag stops hide-to-tray from cancelling it.
                show_panel(&ctx);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                ctx.request_repaint();
                // Failsafe: Exit must always exit. Settings are
                // saved on every change, so if the panel loop is
                // stuck the process still ends and frees the mic.
                std::thread::sleep(Duration::from_secs(2));
                std::process::exit(0);
            }
            Ok(_) => {}
            Err(err) if err.is_disconnected() => return,
            Err(_) => {}
        }
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            let left_click = matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            );
            if left_click {
                show_panel(&ctx);
            }
        }
    });
}

/// A second launch signals this event; showing the existing
/// panel is the whole answer to opening Perfect Voice again.
pub(super) fn spawn_show_listener(ctx: egui::Context, show_event: usize) {
    std::thread::spawn(move || loop {
        // SAFETY: show_event is the CreateEventW handle owned by
        // SingleInstance, kept alive in the Panel for the process.
        let wait =
            unsafe { WaitForSingleObject(HANDLE(show_event as *mut core::ffi::c_void), INFINITE) };
        if wait != WAIT_OBJECT_0 {
            return;
        }
        show_panel(&ctx);
    });
}
