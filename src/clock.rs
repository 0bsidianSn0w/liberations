//! The time, for deciding whether a loan has ended.
//!
//! A Kindle's clock falls back years when its battery runs flat, and anyone can set it. So the
//! latest time ever seen is kept, and time never runs backwards from there.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub struct Clock {
    file: PathBuf,
}

impl Clock {
    pub fn new(home: &Path) -> Self {
        Clock {
            file: home.join("latest-time"),
        }
    }

    /// Seconds since 1970, and never earlier than an answer given before.
    pub fn now(&self) -> io::Result<i64> {
        let system = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        self.advance(system)
    }

    fn advance(&self, system: i64) -> io::Result<i64> {
        let latest = match fs::read_to_string(&self.file) {
            Ok(text) => text.trim().parse().unwrap_or(0),
            Err(e) if e.kind() == io::ErrorKind::NotFound => 0,
            Err(e) => return Err(e),
        };
        if system <= latest {
            return Ok(latest);
        }
        crate::identity::write_private(&self.file, system.to_string().as_bytes())?;
        Ok(system)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_never_runs_backwards() {
        let home = tempfile::tempdir().unwrap();
        let clock = Clock::new(home.path());
        assert_eq!(clock.advance(1000).unwrap(), 1000);
        assert_eq!(clock.advance(5).unwrap(), 1000);
        assert_eq!(Clock::new(home.path()).advance(1001).unwrap(), 1001);
    }
}
