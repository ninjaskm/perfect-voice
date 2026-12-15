use super::*;

pub(super) fn show_panel(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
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
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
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
