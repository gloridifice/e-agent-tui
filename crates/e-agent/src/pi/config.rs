//! Filesystem persistence for frontend configuration in Pi mode.

use std::{
    io::Write,
    path::{Path, PathBuf},
};

use serde::Serialize;

pub use e_tui::Config;

/// Shared frontend configuration, using `~/.config/e` on macOS too.
pub fn config_dir() -> PathBuf {
    user_config_dir().unwrap_or_else(|| PathBuf::from(".e"))
}

pub(crate) fn user_config_dir() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("EAGENT_CONFIG_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
    {
        return Some(path);
    }
    directories::BaseDirs::new().map(|dirs| {
        if cfg!(target_os = "macos") {
            dirs.home_dir().join(".config/e")
        } else {
            dirs.config_dir().join("e")
        }
    })
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.toml")
}

pub fn themes_dir() -> PathBuf {
    config_dir().join("themes")
}

pub fn load() -> Config {
    let mut config = load_shared();
    // Pi's in-process runner uses a runtime-only mode label.
    config.default_mode = "pi".into();
    config
}

pub(crate) fn load_shared() -> Config {
    let path = config_path();
    let mut config = match std::fs::read_to_string(&path) {
        Ok(text) => Config::user_toml_or_default(&text),
        Err(_) => Config::default(),
    };
    config.config_path_display = path.display().to_string();
    let key_path = config_dir().join("key_mapping.toml");
    let mapping = match std::fs::read_to_string(&key_path) {
        Ok(text) => e_tui::key_mapping::KeyMapping::from_user_toml(&text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Default::default()),
        Err(error) => Err(error.to_string()),
    };
    match mapping {
        Ok(mapping) => config.key_mapping = mapping,
        Err(error) => config.key_mapping_error = Some(format!("{}: {error}", key_path.display())),
    }
    config
}

pub fn save(config: &Config, frontend: e_tui::FrontendKind) -> Result<(), String> {
    let _guard = crate::file_opener::CONFIG_WRITE
        .try_lock()
        .map_err(|_| "Frontend config is being updated; try again shortly".to_owned())?;
    let path = config_path();
    if frontend == e_tui::FrontendKind::Dsh {
        save_shared(&path, config, false)
    } else {
        save_to(&path, config)
    }
}

fn save_to(path: &std::path::Path, config: &Config) -> Result<(), String> {
    save_shared(path, config, true)
}

fn save_shared(path: &Path, config: &Config, preserve_mode: bool) -> Result<(), String> {
    let persisted = match std::fs::read_to_string(path) {
        Ok(text) => Config::user_toml_or_default(&text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Config::default(),
        Err(error) => return Err(error.to_string()),
    };
    let mut config = config.clone();
    if preserve_mode {
        // Pi's runtime-only mode must not overwrite the shared DSH default.
        config.default_mode = persisted.default_mode;
    }
    config.file_opener = persisted.file_opener;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    }
    let text = toml::to_string_pretty(&config).map_err(|error| error.to_string())?;
    std::fs::write(path, text).map_err(|error| error.to_string())
}

pub struct ModelAliasSnapshot {
    directory: tempfile::TempDir,
    path: PathBuf,
    current: Vec<u8>,
}

impl ModelAliasSnapshot {
    pub async fn new(config: &Config) -> anyhow::Result<Self> {
        let directory = tokio::task::spawn_blocking(tempfile::tempdir).await??;
        let path = directory.path().join("model-aliases.json");
        let mut snapshot = Self {
            directory,
            path,
            current: Vec::new(),
        };
        snapshot.update(config).await?;
        Ok(snapshot)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub async fn update(&mut self, config: &Config) -> anyhow::Result<()> {
        #[derive(Serialize)]
        struct Alias<'a> {
            letter: char,
            agent: &'static str,
            provider: &'a str,
            model: &'a str,
            thinking: Option<&'a str>,
        }

        let entries: Vec<_> = ('a'..='z')
            .filter_map(|letter| {
                let (agent, mark) = config.marked_route(letter)?;
                Some(Alias {
                    letter,
                    agent: agent.name(),
                    provider: &mark.provider,
                    model: &mark.model,
                    thinking: config.saved_route_effort(agent, &mark.provider, &mark.model),
                })
            })
            .collect();
        let data = serde_json::to_vec(&entries)?;
        if data != self.current {
            let directory = self.directory.path().to_owned();
            let path = self.path.clone();
            self.current = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
                let mut file = tempfile::NamedTempFile::new_in(directory)?;
                file.write_all(&data)?;
                file.persist(path)?;
                Ok(data)
            })
            .await??;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn alias_snapshot_preserves_owner_and_effort_when_reassigned() {
        use e_runtime::BackendId::{Codex, Pi};
        let mut config = Config::default().for_backend("pi");
        config.toggle_route_mark('s', Pi, "shared", "m");
        config.model_default_efforts.set("shared", "m", "high");
        let mut snapshot = ModelAliasSnapshot::new(&config).await.unwrap();
        let entries = |snapshot: &ModelAliasSnapshot| -> serde_json::Value {
            serde_json::from_slice(&std::fs::read(snapshot.path()).unwrap()).unwrap()
        };
        assert_eq!(entries(&snapshot)[0]["agent"], "pi");
        config.toggle_route_mark('s', Codex, "shared", "m");
        snapshot.update(&config).await.unwrap();
        assert_eq!(
            entries(&snapshot),
            serde_json::json!([{"letter":"s","agent":"codex","provider":"shared","model":"m","thinking":null}])
        );
    }

    #[test]
    fn saving_shared_settings_preserves_dsh_mode() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("e/config.toml");
        let mut config = Config {
            default_mode: "pi".into(),
            theme: "dracula".into(),
            ..Config::default()
        };

        config.model_default_efforts.set("p", "m", "high");
        save_to(&path, &config).unwrap();
        let saved = Config::user_toml_or_default(&std::fs::read_to_string(&path).unwrap());
        assert_eq!(saved.model_default_efforts.get("p", "m"), Some("high"));
        assert_eq!(saved.default_mode, Config::default().default_mode);
        assert_eq!(saved.theme, config.theme);

        std::fs::write(&path, "default_mode = 'minimal'\n").unwrap();
        save_to(&path, &config).unwrap();
        let saved = Config::user_toml_or_default(&std::fs::read_to_string(&path).unwrap());
        assert_eq!(saved.default_mode, "minimal");
        assert_eq!(saved.theme, config.theme);
        assert_eq!(saved.model_default_efforts.get("p", "m"), Some("high"));
    }
}
