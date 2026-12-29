//! Writes a file as a whole or not at all.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

use crate::storage::new_id;

/// Write beside the file and swap them, so an older file stays as it is when this fails. The name
/// beside it is a new one, so nothing of the user's is hit.
pub fn whole(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let beside = file.with_file_name(format!("anvillm-{}.tmp", new_id()));
    let mut made = false;
    let done = write_then_swap(file, &beside, bytes, &mut made);
    if done.is_err() && made {
        let _ = fs::remove_file(&beside);
    }
    done
}

fn write_then_swap(file: &Path, beside: &Path, bytes: &[u8], made: &mut bool) -> io::Result<()> {
    // A saved chat is private from the moment the bytes are written.
    let source = File::open(file).ok();
    let keep = source.as_ref().and_then(|handle| handle.metadata().ok());
    let mut out = create_private(beside)?;
    *made = true;
    out.write_all(bytes)?;
    out.sync_all()?;
    if let Some(info) = keep.as_ref() {
        preserve(source.as_ref(), &out, info)?;
    }
    drop(out);
    drop(source);
    fs::rename(beside, file)
}

/// What the replaced file had, when another group can't be given the same access.
fn preserve(source: Option<&File>, staged: &File, info: &fs::Metadata) -> io::Result<()> {
    let _ = source;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let mode = info.permissions().mode();
        let group = staged.metadata()?.gid();
        if mode & 0o070 != 0 && info.gid() != group {
            return Err(io::Error::new(
                io::ErrorKind::Other,
                "the file replaced belongs to another group. Save under a new name instead",
            ));
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(source) = source {
            if copy_acl(source, staged)? {
                return Ok(());
            }
        }
    }
    staged.set_permissions(info.permissions())
}

/// On Linux the whole access policy, including a named-user ACL, goes from the old file to the new.
#[cfg(target_os = "linux")]
fn copy_acl(source: &File, target: &File) -> io::Result<bool> {
    use std::ffi::CString;
    use std::os::raw::{c_char, c_int, c_void};
    use std::os::unix::io::AsRawFd;
    unsafe extern "C" {
        fn fgetxattr(fd: c_int, name: *const c_char, value: *mut c_void, size: usize) -> isize;
        fn fsetxattr(fd: c_int, name: *const c_char, value: *const c_void, size: usize, flags: c_int) -> c_int;
        fn fremovexattr(fd: c_int, name: *const c_char) -> c_int;
    }
    let attr = CString::new("system.posix_acl_access").unwrap();
    let source_fd = source.as_raw_fd();
    let fd = target.as_raw_fd();
    // SAFETY: the file descriptors and the name are valid during the calls.
    let length = unsafe { fgetxattr(source_fd, attr.as_ptr(), std::ptr::null_mut(), 0) };
    if length >= 0 {
        let mut buffer = vec![0_u8; length as usize];
        let read = unsafe { fgetxattr(source_fd, attr.as_ptr(), buffer.as_mut_ptr().cast(), buffer.len()) };
        if read != length {
            return Err(io::Error::last_os_error());
        }
        let wrote = unsafe { fsetxattr(fd, attr.as_ptr(), buffer.as_ptr().cast(), buffer.len(), 0) };
        return match wrote {
            0 => Ok(true),
            _ => Err(io::Error::last_os_error()),
        };
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(61) => {
            // No ACL on the old file: the temporary file must not keep one that the folder gave it.
            let removed = unsafe { fremovexattr(fd, attr.as_ptr()) };
            if removed != 0 {
                let error = io::Error::last_os_error();
                if !matches!(error.raw_os_error(), Some(61) | Some(95)) {
                    return Err(error);
                }
            }
            Ok(false)
        }
        Some(95) => Ok(false),
        _ => Err(error),
    }
}

/// New files are only for their owner. Windows has no such bits.
fn create_private(path: &Path) -> io::Result<File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)
    }
    #[cfg(not(unix))]
    {
        File::create_new(path)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_saved_chat_stays_private() {
        use std::os::unix::fs::PermissionsExt;
        let folder = std::env::temp_dir().join(format!("anvillm-export-{}", new_id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("chat.md");
        whole(&file, b"one").unwrap();
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o077, 0, "no group or others may read it");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
        whole(&file, b"two").unwrap();
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o640, "keeps the file's mode");
        assert_eq!(fs::read(&file).unwrap(), b"two");
        fs::remove_dir_all(folder).unwrap();
    }
}
