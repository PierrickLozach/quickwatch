fn main() {
    // Every app command gets a permission; only the "ui" webview is granted
    // them (capabilities/ui.json). Keep in sync with commands::COMMANDS.
    const COMMANDS: &[&str] = &[
        "store_load",
        "store_save",
        "native_settings_set",
        "browser_open",
        "browser_hide",
        "browser_reveal",
        "browser_bounds",
        "browser_nav",
        "browser_seek",
        "browser_close",
        "browser_cinema",
        "browser_probe",
        "open_external",
        "display_list",
        "display_apply",
        "display_set_lock",
        "display_set_hdr",
        "display_events",
        "display_clear_events",
        "system_checks",
        "system_fix",
        "autostart_get",
        "autostart_set",
        "jw_query",
        "lemmy_get",
        "reddit_read",
        "update_status",
        "update_check",
        "update_restart",
        "app_info",
        "displaylink_status",
        "displaylink_set",
    ];
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run tauri-build");
}
