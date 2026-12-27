// src-tauri/src/lib.rs

mod activity;
mod activity_archive;
mod break_ledger;
mod diagnostics;
mod focus_switches;
#[cfg(desktop)]
mod instance;
/// Pure lifecycle/a11y product contract for issue #30 (compiled with unit tests).
#[cfg(test)]
mod lifecycle_contract;
mod overlay;
mod pre_break_cue;
mod probes;
mod reminder;
mod startup;
mod storage_recovery;
mod tray;

use activity::{
    get_activity_range, get_today_activity, retry_activity_history, start_new_activity_history,
    ActivityTrackerHandle,
};
use break_ledger::{
    get_break_range, get_break_summary, retry_break_ledger, start_new_break_ledger,
    BreakLedgerHandle,
};
use diagnostics::get_diagnostics;
use focus_switches::{
    add_parked_impulse, clear_parked_impulses, get_focus_block_range, get_focus_switch_range,
    get_focus_switch_summary, remove_parked_impulse, retry_focus_switch_history,
    save_focus_preferences, snooze_focus_whisper, start_new_focus_switch_history,
    FocusSwitchHandle,
};
#[cfg(desktop)]
use instance::handle_secondary_launch;
#[cfg(debug_assertions)]
use overlay::schedule_automatic_overlay_test;
use overlay::{
    close_overlay_test, overlay_run_id_from_label, overlay_scene_ready, show_overlay_test,
    OverlayCloseEvent, OverlayController,
};
use pre_break_cue::{
    close_pre_break_cue_test, postpone_pre_break_cue, prepare_pre_break_cue,
    set_pre_break_cue_interactive, set_pre_break_cue_visibility, show_pre_break_cue_test,
    skip_pre_break_cue, PreBreakCueController,
};
use probes::ProbeCache;
use reminder::{
    get_reminder_settings, get_reminder_status, pause_reminders, reset_reminder_settings,
    resume_reminders, retry_reminder_settings, save_reminder_settings,
    start_scheduler as start_reminder_scheduler, take_break_now, ReminderPresentationControllers,
    ReminderReflectionHandles, ReminderSettingsManager,
};
use startup::{get_start_at_login, set_start_at_login};
use std::io;
use tauri::Manager;
use tray::panel::{tray_panel_action, tray_panel_ready, tray_panel_state};
use tray::{dashboard_close_action, DashboardCloseAction, TrayRuntime, TrayStatus};

fn authorize_main_caller(label: &str) -> Result<(), String> {
    if label == "main" {
        Ok(())
    } else {
        Err("this command is only available to the main window".into())
    }
}

/// The author's site, shown as attribution on the dashboard.
const AUTHOR_WEBSITE: &str = "https://abhik.ai";

/// Hands the author's site to the desktop's default browser.
///
/// The address is a constant rather than a parameter, so the dashboard cannot
/// ask the host to open anything else. Unfocus itself still makes no network
/// call; the browser does, and only when the reader asks for it. A failure is
/// reported to the caller, never panics, and never touches the reminder timer.
///
/// The launcher runs off the async runtime so a cold browser start cannot
/// block the command handler.
#[tauri::command]
async fn open_author_website(window: tauri::WebviewWindow) -> Result<(), String> {
    authorize_main_caller(window.label())?;

    #[cfg(target_os = "linux")]
    let mut launcher = {
        let mut launcher = std::process::Command::new("xdg-open");
        launcher.arg(AUTHOR_WEBSITE);
        launcher
    };
    #[cfg(target_os = "macos")]
    let mut launcher = {
        let mut launcher = std::process::Command::new("open");
        launcher.arg(AUTHOR_WEBSITE);
        launcher
    };
    // `start` reads its first quoted argument as the window title, so the empty
    // string is required before the address.
    #[cfg(target_os = "windows")]
    let mut launcher = {
        let mut launcher = std::process::Command::new("cmd");
        launcher.args(["/C", "start", "", AUTHOR_WEBSITE]);
        launcher
    };

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        let status = tauri::async_runtime::spawn_blocking(move || launcher.status())
            .await
            .map_err(|error| format!("could not open {AUTHOR_WEBSITE}: {error}"))?;
        browser_launch_result(status)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    Err(format!(
        "opening the author website is unsupported on {}",
        std::env::consts::OS
    ))
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn browser_launch_result(status: io::Result<std::process::ExitStatus>) -> Result<(), String> {
    match status {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!(
            "could not open {AUTHOR_WEBSITE}: launcher returned {status}"
        )),
        Err(error) => Err(format!("could not open {AUTHOR_WEBSITE}: {error}")),
    }
}

fn setup_app(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "macos")]
    app.set_activation_policy(tauri::ActivationPolicy::Accessory);

    let config_dir = app.path().app_config_dir()?;
    let settings_manager = ReminderSettingsManager::initialize(&config_dir);
    let probe_cache = ProbeCache::start()?;
    let activity_tracker = ActivityTrackerHandle::initialize(&config_dir);
    let break_ledger = BreakLedgerHandle::initialize(&config_dir);
    let focus_switches = FocusSwitchHandle::initialize(&config_dir);
    let overlay_controller = OverlayController::start(app.handle().clone())?;
    let pre_break_cue_controller = PreBreakCueController::default();
    let tray_status = TrayStatus::default();
    if !app.manage(settings_manager.clone()) {
        return Err(io::Error::other("reminder settings were already managed").into());
    }
    if !app.manage(probe_cache.clone()) {
        return Err(io::Error::other("probe cache was already managed").into());
    }
    if !app.manage(activity_tracker.clone()) {
        return Err(io::Error::other("activity tracker was already managed").into());
    }
    if !app.manage(break_ledger.clone()) {
        return Err(io::Error::other("break event ledger was already managed").into());
    }
    if !app.manage(focus_switches.clone()) {
        return Err(io::Error::other("focus switch tracker was already managed").into());
    }
    if !app.manage(overlay_controller.clone()) {
        return Err(io::Error::other("overlay controller was already managed").into());
    }
    if !app.manage(pre_break_cue_controller.clone()) {
        return Err(io::Error::other("pre-break cue controller was already managed").into());
    }
    if !app.manage(tray_status.clone()) {
        return Err(io::Error::other("tray status was already managed").into());
    }
    let reminder_control = start_reminder_scheduler(
        app.handle().clone(),
        probe_cache,
        ReminderReflectionHandles {
            activity_tracker,
            break_ledger,
            focus_switches,
        },
        ReminderPresentationControllers::new(overlay_controller.clone(), pre_break_cue_controller),
        settings_manager,
        tray_status.clone(),
    )?;
    if !app.manage(reminder_control) {
        return Err(io::Error::other("reminder control was already managed").into());
    }
    let tray_runtime = TrayRuntime::install(app, &tray_status);
    #[cfg(desktop)]
    if instance::reveal_after_tray_install(
        instance::is_automatic_launch(&app.env().args_os),
        tray_runtime.can_hide_dashboard(),
    ) {
        instance::reveal_dashboard(app.handle());
    }
    if !app.manage(tray_runtime) {
        return Err(io::Error::other("tray runtime was already managed").into());
    }
    #[cfg(debug_assertions)]
    schedule_automatic_overlay_test(app, overlay_controller, tray_status);
    Ok(())
}

fn handle_main_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    let tauri::WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    api.prevent_close();
    let tray_available = window
        .app_handle()
        .try_state::<TrayRuntime>()
        .is_some_and(|runtime| runtime.can_hide_dashboard());
    match dashboard_close_action(tray_available) {
        DashboardCloseAction::Hide => {
            if let Err(error) = window.hide() {
                eprintln!("could not hide the dashboard into the tray: {error}");
            }
        }
        DashboardCloseAction::Exit => window.app_handle().exit(0),
    }
}

fn handle_overlay_window_event(window: &tauri::Window, event: &tauri::WindowEvent, run_id: u64) {
    let close_event = match event {
        tauri::WindowEvent::CloseRequested { .. } => OverlayCloseEvent::Requested,
        tauri::WindowEvent::Destroyed => OverlayCloseEvent::Destroyed,
        _ => return,
    };
    let prevent_close = window
        .app_handle()
        .state::<OverlayController>()
        .sibling_closed(run_id, window.label().to_owned(), close_event);
    if prevent_close {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
        }
    }
}

fn handle_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    if window.label() == "main" {
        handle_main_window_event(window, event);
    } else if window.label() == tray::panel::LABEL {
        tray::panel::window_event(window, event);
    } else if let Some(run_id) = overlay_run_id_from_label(window.label()) {
        handle_overlay_window_event(window, event, run_id);
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut context = tauri::generate_context!();
    #[cfg(desktop)]
    instance::configure_initial_window(
        context.config_mut(),
        instance::is_automatic_launch(&std::env::args_os().collect::<Vec<_>>()),
    );
    let builder = tauri::Builder::default();
    // Instance coordination must be the first plugin so a secondary process
    // exits before setup can load settings or start any Unfocus worker.
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(
        |app, arguments, _working_directory| handle_secondary_launch(app, &arguments),
    ));
    #[cfg(target_os = "macos")]
    let builder = builder.plugin(tauri_nspanel::init());

    builder
        .setup(setup_app)
        .on_window_event(handle_window_event)
        .invoke_handler(tauri::generate_handler![
            tray_panel_state,
            tray_panel_action,
            tray_panel_ready,
            get_diagnostics,
            get_start_at_login,
            set_start_at_login,
            get_today_activity,
            get_activity_range,
            retry_activity_history,
            start_new_activity_history,
            get_break_range,
            get_break_summary,
            retry_break_ledger,
            start_new_break_ledger,
            get_focus_switch_summary,
            get_focus_switch_range,
            get_focus_block_range,
            save_focus_preferences,
            snooze_focus_whisper,
            add_parked_impulse,
            remove_parked_impulse,
            clear_parked_impulses,
            retry_focus_switch_history,
            start_new_focus_switch_history,
            get_reminder_settings,
            retry_reminder_settings,
            get_reminder_status,
            save_reminder_settings,
            reset_reminder_settings,
            pause_reminders,
            resume_reminders,
            take_break_now,
            show_overlay_test,
            close_overlay_test,
            show_pre_break_cue_test,
            close_pre_break_cue_test,
            overlay_scene_ready,
            set_pre_break_cue_visibility,
            prepare_pre_break_cue,
            skip_pre_break_cue,
            postpone_pre_break_cue,
            set_pre_break_cue_interactive,
            open_author_website
        ])
        .run(context)
        .expect("error while running Unfocus");
}

#[cfg(test)]
mod tests {
    use super::browser_launch_result;
    use std::process::Command;

    #[test]
    fn browser_launcher_nonzero_exit_is_an_error() {
        #[cfg(unix)]
        let status = Command::new("sh").args(["-c", "exit 1"]).status().unwrap();
        #[cfg(windows)]
        let status = Command::new("cmd").args(["/C", "exit 1"]).status().unwrap();

        assert!(browser_launch_result(Ok(status)).is_err());
    }
}
