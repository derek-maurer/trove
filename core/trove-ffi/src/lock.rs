//! Cross-session vault sync lock.
//!
//! Hub sync, LAN sync and the Android background worker each open their own
//! `Vault` session against the same data directory. Without serialization two
//! sessions could both replay remote ops and append duplicate frames to
//! `ops.bin`. An advisory `flock` on `<vault>/.sync.lock` serializes sync
//! sessions across threads and processes; the lock is released automatically
//! on drop or process death.

use crate::{ffi_err, FfiError};
use std::fs::{File, OpenOptions};
use std::os::unix::io::AsRawFd;
use std::path::Path;
use std::time::Duration;

pub struct VaultSyncLock {
    file: File,
}

impl VaultSyncLock {
    pub async fn acquire(data_dir: &str) -> Result<Self, FfiError> {
        let dir = Path::new(data_dir);
        if !dir.is_dir() {
            return Err(ffi_err("vault directory does not exist"));
        }
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(dir.join(".sync.lock"))
            .map_err(|e| ffi_err(format!("open sync lock failed: {e}")))?;
        let fd = file.as_raw_fd();
        for _ in 0..480 {
            let rc = unsafe { libc::flock(fd, libc::LOCK_EX | libc::LOCK_NB) };
            if rc == 0 {
                return Ok(Self { file });
            }
            let err = std::io::Error::last_os_error();
            if err.kind() != std::io::ErrorKind::WouldBlock
                && err.raw_os_error() != Some(libc::EWOULDBLOCK)
            {
                return Err(ffi_err(format!("sync lock failed: {err}")));
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        Err(ffi_err("another sync is already running for this vault"))
    }
}

impl Drop for VaultSyncLock {
    fn drop(&mut self) {
        unsafe {
            libc::flock(self.file.as_raw_fd(), libc::LOCK_UN);
        }
    }
}
