//! Quickwatch: every streaming service in one window, for macOS and Windows.

mod adblock;
mod browser;
mod commands;
mod display;
mod jellyfin;
mod logfile;
mod media;
mod mp4fix;
mod smb;
mod sources;
mod displaylink;
mod social;
mod state;
mod store;
mod transcode;
mod updates;
#[cfg(target_os = "macos")]
pub(crate) mod webcrypto_key;

use std::sync::Arc;

use tauri::{LogicalPosition, LogicalSize, Manager, WebviewUrl, WindowEvent};

use browser::{Browser, MAIN_WINDOW, UI_WEBVIEW};
use display::watchdog::{DisplayEvent, LockConfig, Watchdog};
use social::Social;
use state::{AppState, NativeSettings};
use store::Store;
use updates::Updates;

fn restore_native_state(app: &tauri::App, store: &Store) {
    // The UI sends its settings at startup too; reading them here lets the
    // display lock apply before the interface has loaded.
    let settings = store.load("settings").ok().flatten().unwrap_or_default();
    if let Some(native) = settings.get("native").cloned() {
        if let Ok(native) = serde_json::from_value::<NativeSettings>(native) {
            *app.state::<AppState>().settings.lock() = native;
        }
    }
    let watchdog = app.state::<Watchdog>();
    if let Some(lock) = settings.pointer("/display/lock").cloned() {
        if let Ok(lock) = serde_json::from_value::<Option<LockConfig>>(lock) {
            watchdog.set_lock(lock);
        }
    }
    if let Some(events) = store.load("display-log").ok().flatten() {
        if let Ok(events) = serde_json::from_value::<Vec<DisplayEvent>>(events) {
            watchdog.load_events(events);
        }
    }
}

fn create_main_window(app: &tauri::App) -> tauri::Result<()> {
    // Started at login with --background: keep the display lock running
    // without showing the window.
    let background = std::env::args().any(|a| a == "--background");
    let window = tauri::window::WindowBuilder::new(app, MAIN_WINDOW)
        .visible(!background)
        .title("Quickwatch")
        .inner_size(1360.0, 860.0)
        .min_inner_size(960.0, 600.0)
        .center()
        .build()?;
    let scale = window.scale_factor()?;
    let size = window.inner_size()?.to_logical::<f64>(scale);
    #[allow(unused_mut)]
    let mut ui = tauri::webview::WebviewBuilder::new(UI_WEBVIEW, WebviewUrl::App("index.html".into())).auto_resize();
    #[cfg(windows)]
    {
        ui = ui.additional_browser_args(&browser::webview2_args());
    }
    window.add_child(ui, LogicalPosition::new(0.0, 0.0), LogicalSize::new(size.width, size.height))?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_window(MAIN_WINDOW) {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            if let Ok(dir) = app.path().app_log_dir() {
                logfile::init(&dir);
            }
            let data_dir = app.path().app_data_dir()?;
            let store = Store::new(data_dir)?;
            app.manage(AppState::default());
            app.manage(Watchdog::default());
            restore_native_state(app, &store);
            app.manage(store);
            let adblock = Arc::new(adblock::AdBlock::new(app.path().app_data_dir()?));
            app.manage(adblock.clone());
            adblock.spawn_refresh(app.handle().clone());
            #[cfg(target_os = "macos")]
            adblock::macos::compile(app.handle(), &adblock);
            let cache = app.path().app_cache_dir().unwrap_or_else(|_| std::env::temp_dir().join("quickwatch"));
            app.manage(Arc::new(media::MediaServer::start(transcode::Transcoder::new(cache))?));
            app.manage(Arc::new(sources::Shares::default()));
            let browser = Arc::new(Browser::default());
            app.manage(browser.clone());
            app.manage(Arc::new(Social::new()));
            let updates = Arc::new(Updates::default());
            app.manage(updates.clone());

            // Apply the locked display mode before anything plays.
            let watchdog = app.state::<Watchdog>().inner().clone();
            watchdog.apply_at_launch(app.handle());
            watchdog.spawn(app.handle().clone());

            create_main_window(app)?;
            // The UI webview now exists, so WebKit's delegate class is
            // registered: give it Quickwatch's own WebCrypto key before any
            // service opens (no more keychain password prompts on macOS).
            #[cfg(target_os = "macos")]
            webcrypto_key::load(&app.path().app_data_dir()?, &app.config().identifier);
            browser.spawn_poller(app.handle().clone());
            updates.spawn(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != MAIN_WINDOW {
                return;
            }
            let app = window.app_handle();
            match event {
                WindowEvent::Resized(_) => {
                    let browser = app.state::<Arc<Browser>>();
                    if browser.is_cinema() {
                        browser.reveal(app);
                    }
                }
                WindowEvent::CloseRequested { .. } => {
                    app.state::<Watchdog>().release();
                    let updates = app.state::<Arc<Updates>>();
                    if updates.has_pending() {
                        // Windows: run the installer now that the user is leaving.
                        updates.install_pending(app);
                    }
                }
                WindowEvent::Destroyed => {
                    // Closing the main window quits, hidden helper windows included.
                    app.exit(0);
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::store_load,
            commands::store_save,
            commands::native_settings_set,
            commands::browser_open,
            commands::browser_hide,
            commands::browser_reveal,
            commands::browser_bounds,
            commands::browser_nav,
            commands::browser_seek,
            commands::browser_close,
            commands::browser_cinema,
            commands::browser_probe,
            commands::open_external,
            commands::display_list,
            commands::display_apply,
            commands::display_set_lock,
            commands::display_set_hdr,
            commands::display_events,
            commands::display_clear_events,
            commands::system_checks,
            commands::system_fix,
            commands::autostart_get,
            commands::autostart_set,
            commands::jw_query,
            commands::lemmy_get,
            commands::reddit_read,
            commands::update_status,
            commands::update_check,
            commands::update_restart,
            commands::app_info,
            commands::displaylink_status,
            commands::displaylink_set,
            sources::source_fetch,
            sources::source_stream_url,
            sources::smb_connect,
            sources::smb_list,
            sources::smb_file_url,
            sources::smb_disconnect,
            sources::external_player_name,
            sources::open_in_external_player,
            sources::proxy_test,
            sources::source_probe,
            sources::ui_log,
            jellyfin::jellyfin_api,
            sources::local_play,
            sources::remote_play,
            sources::transcode_stop,
            sources::transcode_available,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Quickwatch");
}

#[cfg(test)]
mod tests {
    #[test]
    fn command_list_matches_build_manifest() {
        let build = include_str!("../build.rs");
        for command in crate::commands::COMMANDS {
            assert!(build.contains(&format!("\"{command}\"")), "{command} missing from build.rs");
        }
        let capability = include_str!("../capabilities/ui.json");
        for command in crate::commands::COMMANDS {
            let permission = format!("\"allow-{}\"", command.replace('_', "-"));
            assert!(capability.contains(&permission), "{permission} missing from capabilities/ui.json");
        }
    }
}
