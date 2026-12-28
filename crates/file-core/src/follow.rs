//! Where a file went while it was open: another program moved it, or
//! renamed a folder over it, and the file's own handle still knows.

use std::path::PathBuf;

/// Whether `where_now` can answer here, and so whether a file is worth
/// holding open to follow. Windows cannot, and there a folder is not let
/// be renamed while a file in it is open: held, the file's folder could
/// not be renamed by the agent or the person at all.
pub const CAN_FOLLOW: bool = cfg!(any(target_os = "macos", target_os = "ios", target_os = "linux"));

/// Whether an open file is the one a path has now: a file is often written by
/// putting a new one in its place, and the handle then has the old one, which
/// goes nowhere.
pub fn is_same(file: &std::fs::File, there: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        file.metadata().is_ok_and(|m| (m.dev(), m.ino()) == (there.dev(), there.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = (file, there);
        true
    }
}

/// Where an open file is now, as the system knows it: a file renamed or
/// moved, or a folder over it renamed, by another program (the agent, the
/// Finder) is still the file the handle has open. macOS asks the handle
/// (`F_GETPATH`), Linux its entry in `/proc/self/fd`. None on Windows,
/// where a file moved by another program is found again only when opened
/// again, and for a file no longer anywhere.
pub fn where_now(file: &std::fs::File) -> Option<PathBuf> {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::io::AsRawFd;
        let mut buf = vec![0u8; libc::PATH_MAX as usize];
        if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETPATH, buf.as_mut_ptr()) } == -1 {
            return None;
        }
        let end = buf.iter().position(|b| *b == 0)?;
        Some(PathBuf::from(std::ffi::OsStr::from_bytes(&buf[..end])))
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::io::AsRawFd;
        let path = std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())).ok()?;
        // A file removed is named "<path> (deleted)" there.
        (!path.to_string_lossy().ends_with(" (deleted)")).then_some(path)
    }
    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "linux")))]
    {
        let _ = file;
        None
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_file_put_in_anothers_place_is_another() {
        let dir = std::env::temp_dir().join(format!("file-core-follow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (path, new) = (dir.join("a.txt"), dir.join("a.tmp"));
        std::fs::write(&path, "one").unwrap();
        let held = std::fs::File::open(&path).unwrap();
        std::fs::write(&path, "two").unwrap();
        assert!(is_same(&held, &std::fs::metadata(&path).unwrap()));
        std::fs::write(&new, "three").unwrap();
        std::fs::rename(&new, &path).unwrap();
        assert!(!is_same(&held, &std::fs::metadata(&path).unwrap()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
