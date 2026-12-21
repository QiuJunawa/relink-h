//! One-shot marker written by `relink-h apply` / `relink-h build --apply-out`.
//!
//! After a relink weave succeeds, relink-h creates `<exe>.relink-fresh` beside
//! the output executable. The next start of that executable consumes (and
//! deletes) the marker and shows the Relink module-loading front screen
//! (`HORIZON / with RELINK.` with the overall and per-mod progress bars,
//! window title `Horizon*`). Every ordinary later start sees no marker and
//! uses Horizon's stock boot screen again.

use std::path::{Path, PathBuf};

/// Appended to the executable's full path: `horizon-moded.exe.relink-fresh`.
pub const MARKER_SUFFIX: &str = ".relink-fresh";

/// The marker path for `exe` (same OsString append relink-h uses).
pub fn marker_path_for(exe: &Path) -> PathBuf {
    let mut name = exe.as_os_str().to_owned();
    name.push(MARKER_SUFFIX);
    PathBuf::from(name)
}

/// Consumes the marker beside `exe`: true once if it existed, and removes it.
pub fn take_marker_at(exe: &Path) -> bool {
    let marker = marker_path_for(exe);
    if marker.is_file() {
        let _ = std::fs::remove_file(&marker);
        true
    } else {
        false
    }
}

/// Consumes the one-shot marker beside the running executable.
pub fn take_fresh_marker() -> bool {
    std::env::current_exe()
        .ok()
        .is_some_and(|exe| take_marker_at(&exe))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marker_is_consumed_once() {
        let dir = std::env::temp_dir().join(format!(
            "horizon-relink-boot-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("horizon-moded.exe");
        let marker = marker_path_for(&exe);
        assert_eq!(
            marker.file_name().unwrap().to_string_lossy(),
            "horizon-moded.exe.relink-fresh"
        );
        assert!(!take_marker_at(&exe));
        std::fs::write(&marker, b"fresh").unwrap();
        assert!(take_marker_at(&exe));
        assert!(!marker.exists());
        assert!(!take_marker_at(&exe));
        let _ = std::fs::remove_dir_all(&dir);
    }
}