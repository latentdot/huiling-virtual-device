//! One desktop controller per user, including across release directories.
//! The OS releases the lock on exit or crash. Never remove the lock file.
use std::{fs::File, io, path::Path};
fn acquire(dir: &Path) -> io::Result<Option<File>> {
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("desktop.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(e)) => Err(e),
    }
}
#[cfg(target_os = "macos")]
fn activate_previous() -> bool {
    use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication};
    use objc2_foundation::NSString;
    let id = NSString::from_str("com.huilingaiot.virtual-device");
    let apps = NSRunningApplication::runningApplicationsWithBundleIdentifier(&id);
    for app in apps.iter() {
        if app.processIdentifier() != std::process::id() as i32 && !app.isTerminated() {
            app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows);
            return true;
        }
    }
    false
}

pub fn claim() -> anyhow::Result<Option<File>> {
    let file = acquire(&hvd_device::data_dir()?)?;
    // Earlier macOS previews did not have a file lock. Detect those before
    // creating a webview, audio stream or authorization prompt.
    #[cfg(target_os = "macos")]
    if objc2::rc::autoreleasepool(|_| activate_previous()) {
        return Ok(None);
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn excludes_a_second_build_and_allows_restart() -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!("hvd-lock-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let first = acquire(&dir)?.unwrap();
        assert!(acquire(&dir)?.is_none());
        drop(first);
        assert!(acquire(&dir)?.is_some());
        std::fs::remove_file(dir.join("desktop.lock"))?;
        std::fs::remove_dir(dir)
    }
}
