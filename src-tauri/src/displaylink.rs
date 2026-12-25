//! DisplayLink docks drive their screens by capturing the screen image
//! continuously. While such a capture runs, macOS hides protected (DRM)
//! video: the sound and subtitles play over a black picture, in Quickwatch as
//! in Safari or Chrome. No app can get around it; the fix is to quit
//! DisplayLink Manager while watching on the Mac, or to plug screens without
//! DisplayLink.

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const BUNDLE_ID: &str = "com.displaylink.DisplayLinkUserAgent";

#[cfg(target_os = "macos")]
fn running_apps() -> Vec<objc2::rc::Retained<objc2_app_kit::NSRunningApplication>> {
    let id = objc2_foundation::NSString::from_str(BUNDLE_ID);
    objc2_app_kit::NSRunningApplication::runningApplicationsWithBundleIdentifier(&id).to_vec()
}

pub fn running() -> bool {
    #[cfg(target_os = "macos")]
    {
        !running_apps().is_empty()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// Quit (false) or start again (true) DisplayLink Manager.
pub fn set_running(on: bool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        if on {
            let status = std::process::Command::new("/usr/bin/open")
                .args(["-g", "-b", BUNDLE_ID])
                .status()
                .map_err(|e| e.to_string())?;
            return if status.success() { Ok(()) } else { Err("DisplayLink Manager could not be started".into()) };
        }
        for app in running_apps() {
            app.terminate();
        }
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = on;
        Err("DisplayLink control is only needed on macOS".into())
    }
}
