//! JSON state store and XDG directory resolution.

use crate::fsx::{self, FsError};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::HashMap;
use std::fs;
use std::io;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};

/// Directory name used under the config and data homes.
pub const APP_DIR: &str = "fg-scaler-assistant";

/// Errors from the state store.
#[derive(Debug, thiserror::Error)]
pub enum StateError {
    /// A file operation failed.
    #[error(transparent)]
    Fs(#[from] FsError),
    /// The state could not be serialised.
    #[error("cannot serialise state: {0}")]
    Serialize(#[from] serde_json::Error),
}

/// Result of [`StateStore::load`].
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded<T> {
    /// The loaded state, or the default.
    pub value: T,
    /// True when the file was corrupt and moved aside to `<name>.corrupt`.
    pub was_corrupt: bool,
}

/// A JSON file holding a value of type `T`.
#[derive(Debug, Clone)]
pub struct StateStore<T> {
    path: PathBuf,
    _marker: PhantomData<fn() -> T>,
}

impl<T: Serialize + DeserializeOwned + Default> StateStore<T> {
    /// Binds a store to `path`.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            _marker: PhantomData,
        }
    }

    /// The bound file path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Loads the state: default when missing, default plus `was_corrupt` when
    /// the file cannot be parsed (the file is moved to `<name>.corrupt`).
    pub fn load(&self) -> Result<Loaded<T>, StateError> {
        let bytes = match fs::read(&self.path) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(Loaded {
                    value: T::default(),
                    was_corrupt: false,
                });
            }
            Err(source) => {
                return Err(FsError::Io {
                    path: self.path.clone(),
                    source,
                }
                .into());
            }
        };
        match serde_json::from_slice::<T>(&bytes) {
            Ok(value) => Ok(Loaded {
                value,
                was_corrupt: false,
            }),
            Err(_) => {
                let mut name = self.path.file_name().unwrap_or_default().to_os_string();
                name.push(".corrupt");
                let dest = self.path.with_file_name(name);
                fs::rename(&self.path, &dest)
                    .map_err(|source| FsError::Io { path: dest, source })?;
                Ok(Loaded {
                    value: T::default(),
                    was_corrupt: true,
                })
            }
        }
    }

    /// Atomically saves `value` as pretty JSON (2-space indent).
    pub fn save(&self, value: &T) -> Result<(), StateError> {
        let mut bytes = serde_json::to_vec_pretty(value)?;
        bytes.push(b'\n');
        fsx::atomic_write(&self.path, &bytes)?;
        Ok(())
    }
}

/// Resolved XDG base directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dirs {
    /// Config home (`HOST_XDG_CONFIG_HOME`, `XDG_CONFIG_HOME`, or `~/.config`).
    pub config_home: PathBuf,
    /// Data home (`HOST_XDG_DATA_HOME`, `XDG_DATA_HOME`, or `~/.local/share`).
    pub data_home: PathBuf,
    /// `XDG_RUNTIME_DIR` when set to an absolute path.
    pub runtime_dir: Option<PathBuf>,
}

/// Returns the variable's value when set to an absolute path.
fn abs_var(env: &HashMap<String, String>, key: &str) -> Option<PathBuf> {
    env.get(key).map(PathBuf::from).filter(|p| p.is_absolute())
}

impl Dirs {
    /// Resolves directories from an injected environment and home directory.
    pub fn from_map(env: &HashMap<String, String>, home: &Path) -> Self {
        let config_home = abs_var(env, "HOST_XDG_CONFIG_HOME")
            .or_else(|| abs_var(env, "XDG_CONFIG_HOME"))
            .unwrap_or_else(|| home.join(".config"));
        let data_home = abs_var(env, "HOST_XDG_DATA_HOME")
            .or_else(|| abs_var(env, "XDG_DATA_HOME"))
            .unwrap_or_else(|| home.join(".local/share"));
        Self {
            config_home,
            data_home,
            runtime_dir: abs_var(env, "XDG_RUNTIME_DIR"),
        }
    }

    /// Resolves directories from the process environment (`HOME` for the home dir).
    pub fn from_env() -> Self {
        let env: HashMap<String, String> = std::env::vars().collect();
        let home = abs_var(&env, "HOME").unwrap_or_else(|| PathBuf::from("/"));
        Self::from_map(&env, &home)
    }

    /// `<config_home>/fg-scaler-assistant`.
    pub fn app_config(&self) -> PathBuf {
        self.config_home.join(APP_DIR)
    }

    /// `<data_home>/fg-scaler-assistant`.
    pub fn app_data(&self) -> PathBuf {
        self.data_home.join(APP_DIR)
    }
}
