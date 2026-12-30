//! Private, short-lived home for fake login files.
use std::{fs, path::PathBuf, time::SystemTime};
pub struct Home(pub PathBuf);

impl Home {
    pub fn create() -> std::io::Result<Self> {
        let tick = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_err(std::io::Error::other)?
            .as_nanos();
        let path = std::env::temp_dir().join(format!("rust-login-test-{}-{tick}", std::process::id()));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
