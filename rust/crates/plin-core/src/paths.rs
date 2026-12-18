use std::env;
use std::ffi::OsString;
use std::path::PathBuf;

use crate::error::{PlinError, Result};

/// XDG base directory model used by Plin.
///
/// Paths can be constructed from the process environment with
/// [`XdgPaths::from_env`] or from an injected lookup function with
/// [`XdgPaths::from_lookup`], which makes tests deterministic without mutating
/// process-wide environment variables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XdgPaths {
    pub config_home: PathBuf,
    pub data_home: PathBuf,
    pub state_home: PathBuf,
    pub cache_home: PathBuf,
    pub runtime_dir: Option<PathBuf>,
}

impl XdgPaths {
    /// Resolves XDG base directories from the current process environment.
    pub fn from_env() -> Result<Self> {
        Self::from_lookup(|key| env::var_os(key))
    }

    /// Resolves XDG base directories from a supplied variable lookup.
    ///
    /// Non-absolute or empty XDG values are ignored per the XDG Base Directory
    /// Specification. `HOME` is required.
    pub fn from_lookup<F>(lookup: F) -> Result<Self>
    where
        F: Fn(&str) -> Option<OsString>,
    {
        let home = lookup("HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| PlinError::invalid_path("$HOME", "HOME is not set"))?;

        let xdg_or = |key: &str, fallback: &str| -> PathBuf {
            lookup(key)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .unwrap_or_else(|| home.join(fallback))
        };

        let runtime_dir = lookup("XDG_RUNTIME_DIR")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .filter(|path| path.is_absolute());

        Ok(Self {
            config_home: xdg_or("XDG_CONFIG_HOME", ".config"),
            data_home: xdg_or("XDG_DATA_HOME", ".local/share"),
            state_home: xdg_or("XDG_STATE_HOME", ".local/state"),
            cache_home: xdg_or("XDG_CACHE_HOME", ".cache"),
            runtime_dir,
        })
    }

    pub fn config_dir(&self) -> PathBuf {
        self.config_home.join("plin")
    }

    pub fn config_file(&self) -> PathBuf {
        self.config_dir().join("config.toml")
    }

    pub fn config_backup_file(&self) -> PathBuf {
        self.config_dir().join("config.toml.bak")
    }

    pub fn data_dir(&self) -> PathBuf {
        self.data_home.join("plin")
    }

    pub fn runtimes_dir(&self) -> PathBuf {
        self.data_dir().join("runtimes")
    }

    pub fn generated_dir(&self) -> PathBuf {
        self.data_dir().join("generated")
    }

    pub fn backups_dir(&self) -> PathBuf {
        self.data_dir().join("backups")
    }

    pub fn exports_dir(&self) -> PathBuf {
        self.data_dir().join("exports")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.data_dir().join("logs")
    }

    pub fn feed_dir(&self) -> PathBuf {
        self.data_dir().join("feed")
    }

    pub fn state_dir(&self) -> PathBuf {
        self.state_home.join("plin")
    }

    pub fn state_db(&self) -> PathBuf {
        self.state_dir().join("state.db")
    }

    pub fn runtime_plin_dir(&self) -> Option<PathBuf> {
        self.runtime_dir.as_ref().map(|path| path.join("plin"))
    }

    pub fn socket_path(&self) -> Option<PathBuf> {
        self.runtime_plin_dir().map(|path| path.join("plind.sock"))
    }

    pub fn lock_path(&self) -> Option<PathBuf> {
        self.runtime_plin_dir().map(|path| path.join("plind.lock"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn lookup_from(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let map: HashMap<String, OsString> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), OsString::from(value)))
            .collect();
        move |key| map.get(key).cloned()
    }

    #[test]
    fn defaults_when_xdg_vars_absent() {
        let paths = XdgPaths::from_lookup(lookup_from(&[("HOME", "/home/tester")])).unwrap();
        assert_eq!(paths.config_home, PathBuf::from("/home/tester/.config"));
        assert_eq!(paths.data_home, PathBuf::from("/home/tester/.local/share"));
        assert_eq!(paths.state_home, PathBuf::from("/home/tester/.local/state"));
        assert_eq!(paths.cache_home, PathBuf::from("/home/tester/.cache"));
        assert_eq!(paths.runtime_dir, None);

        assert_eq!(
            paths.config_file(),
            PathBuf::from("/home/tester/.config/plin/config.toml")
        );
        assert_eq!(
            paths.config_backup_file(),
            PathBuf::from("/home/tester/.config/plin/config.toml.bak")
        );
        assert_eq!(
            paths.data_dir(),
            PathBuf::from("/home/tester/.local/share/plin")
        );
        assert_eq!(
            paths.runtimes_dir(),
            PathBuf::from("/home/tester/.local/share/plin/runtimes")
        );
        assert_eq!(
            paths.generated_dir(),
            PathBuf::from("/home/tester/.local/share/plin/generated")
        );
        assert_eq!(
            paths.state_db(),
            PathBuf::from("/home/tester/.local/state/plin/state.db")
        );
        assert_eq!(paths.runtime_plin_dir(), None);
        assert_eq!(paths.socket_path(), None);
    }

    #[test]
    fn absolute_xdg_overrides_are_used() {
        let paths = XdgPaths::from_lookup(lookup_from(&[
            ("HOME", "/home/tester"),
            ("XDG_CONFIG_HOME", "/cfg"),
            ("XDG_DATA_HOME", "/data"),
            ("XDG_STATE_HOME", "/state"),
            ("XDG_CACHE_HOME", "/cache"),
            ("XDG_RUNTIME_DIR", "/run/user/1000"),
        ]))
        .unwrap();
        assert_eq!(paths.config_file(), PathBuf::from("/cfg/plin/config.toml"));
        assert_eq!(paths.data_dir(), PathBuf::from("/data/plin"));
        assert_eq!(paths.state_db(), PathBuf::from("/state/plin/state.db"));
        assert_eq!(paths.cache_home, PathBuf::from("/cache"));
        assert_eq!(paths.runtime_dir, Some(PathBuf::from("/run/user/1000")));
        assert_eq!(
            paths.runtime_plin_dir(),
            Some(PathBuf::from("/run/user/1000/plin"))
        );
        assert_eq!(
            paths.socket_path(),
            Some(PathBuf::from("/run/user/1000/plin/plind.sock"))
        );
    }

    #[test]
    fn relative_or_empty_xdg_values_fall_back() {
        let paths = XdgPaths::from_lookup(lookup_from(&[
            ("HOME", "/home/tester"),
            ("XDG_CONFIG_HOME", "relative/config"),
            ("XDG_DATA_HOME", ""),
            ("XDG_RUNTIME_DIR", "relative/run"),
        ]))
        .unwrap();
        assert_eq!(paths.config_home, PathBuf::from("/home/tester/.config"));
        assert_eq!(paths.data_home, PathBuf::from("/home/tester/.local/share"));
        assert_eq!(paths.runtime_dir, None);
    }

    #[test]
    fn missing_home_is_an_error() {
        let err = XdgPaths::from_lookup(lookup_from(&[])).unwrap_err();
        assert!(err.to_string().contains("HOME"));
    }
}
