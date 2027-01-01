//! Where data is stored.

use std::path::{Path, PathBuf};

/// A file with this name beside the executable switches to portable mode.
pub const PORTABLE_MARKER: &str = "portable.txt";

#[derive(Clone, Debug)]
pub struct Paths {
    pub root: PathBuf,
}

impl Paths {
    /// `KEYWRIGHT_DATA`, then a `data` folder beside a portable executable, then the
    /// application data folder of the system.
    pub fn locate() -> Self {
        if let Some(dir) = std::env::var_os("KEYWRIGHT_DATA").filter(|d| !d.is_empty()) {
            return Self { root: dir.into() };
        }
        let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_owned));
        if let Some(dir) = exe_dir.filter(|d| d.join(PORTABLE_MARKER).is_file()) {
            return Self { root: dir.join("data") };
        }
        let root = directories::ProjectDirs::from("", "", "Keywright")
            .map_or_else(|| PathBuf::from("keywright-data"), |d| d.data_dir().to_owned());
        Self { root }
    }

    pub fn create(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.root)
    }

    pub fn database(&self) -> PathBuf {
        self.root.join("keywright.db")
    }

    pub fn log(&self) -> PathBuf {
        self.root.join("keywright.log")
    }

    pub fn settings(&self, profile: i64) -> PathBuf {
        self.root.join(format!("settings-{profile}.toml"))
    }

    pub fn app_state(&self) -> PathBuf {
        self.root.join("app.toml")
    }
}
