//! Private folders in memory, one for each open book.
//!
//! Each is named after the process reading the book, so one left behind by a crash can be told
//! from one in use and cleared away.

use crate::{Error, Result};
use rustix::process::{Pid, test_kill_process};
use std::{
    fs, io,
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};
use tempfile::TempDir;

/// Memory left alone for the Kindle itself and for KOReader's cache of the book.
const SPARE: u64 = 48 << 20;

pub struct Ram {
    root: PathBuf,
}

impl Ram {
    /// `root` must be on a file system that lives in memory, which `LIBERATIONS_RAM` can override
    /// for tests.
    pub fn open(root: &Path) -> Result<Self> {
        match fs::DirBuilder::new().mode(0o700).create(root) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e.into()),
            _ => {}
        }
        // Anyone can make folders in /dev/shm, so one that was already there may not be ours.
        let meta = fs::symlink_metadata(root)?;
        if !meta.is_dir() || meta.uid() != rustix::process::geteuid().as_raw() {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied).into());
        }
        fs::set_permissions(root, fs::Permissions::from_mode(0o700))?;
        Ok(Ram {
            root: root.to_owned(),
        })
    }

    pub fn folder(&self, owner: u32) -> Result<TempDir> {
        self.sweep()?;
        Ok(tempfile::Builder::new()
            .prefix(&format!("{owner}-"))
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in(&self.root)?)
    }

    /// How big a book may be. The file system's own limit can be more than the memory there is.
    pub fn room(&self) -> Result<u64> {
        let fs = rustix::fs::statvfs(&self.root).map_err(io::Error::from)?;
        let memory = memory_available(&fs::read_to_string("/proc/meminfo")?).unwrap_or(u64::MAX);
        (fs.f_bavail * fs.f_frsize)
            .min(memory)
            .checked_sub(SPARE)
            .ok_or(Error::NoRoom)
    }

    /// Removes one of our folders, and nothing else.
    pub fn remove(&self, folder: &Path) -> Result<()> {
        if folder.parent() != Some(&self.root) || folder.file_name().is_none() {
            return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
        }
        match fs::remove_dir_all(folder) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    fn sweep(&self) -> Result<()> {
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            let name = entry.file_name();
            let owner = name
                .to_str()
                .and_then(|n| n.split('-').next())
                .and_then(|n| n.parse().ok());
            let alive = owner
                .and_then(Pid::from_raw)
                .is_some_and(|p| test_kill_process(p).is_ok());
            if !alive {
                self.remove(&entry.path())?;
            }
        }
        Ok(())
    }
}

fn memory_available(meminfo: &str) -> Option<u64> {
    let kilobytes = |name| -> Option<u64> {
        let line = meminfo.lines().find_map(|l| l.strip_prefix(name))?;
        line.split_whitespace().next()?.parse().ok()
    };
    // Kernels before 3.14, on older Kindles, don't work out MemAvailable.
    let available = kilobytes("MemAvailable:")
        .or_else(|| Some(kilobytes("MemFree:")? + kilobytes("Cached:")?))?;
    Some(available * 1024)
}

#[cfg(test)]
mod tests {
    use super::memory_available;

    #[test]
    fn memory_is_read_on_new_and_old_kernels() {
        let old = "MemTotal: 9 kB\nMemFree: 2 kB\nBuffers: 1 kB\nCached: 3 kB\n";
        assert_eq!(memory_available(old), Some(5 * 1024));
        assert_eq!(
            memory_available(&format!("{old}MemAvailable: 4 kB\n")),
            Some(4 * 1024)
        );
        assert_eq!(memory_available(""), None);
    }
}
