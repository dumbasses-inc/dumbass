//! Application settings loaded from TOML and environment variables.

use crate::config::{
    opentelemetry::OpenTelemetryConfig,
    provider::{ProviderId, ProvidersConfig},
};
use config::{Config, ConfigError, Environment, File};
use serde::Deserialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub mod home;
pub mod opentelemetry;
pub mod provider;

#[derive(Clone, Default, Deserialize, serde::Serialize)]
pub struct AppConfig {
    #[serde(default)]
    pub opentelemetry: OpenTelemetryConfig,
    #[serde(default)]
    pub provider: ProvidersConfig,
    pub model: Option<ModelConfig>,
}

impl AppConfig {
    pub fn path() -> Result<PathBuf, std::io::Error> {
        Ok(home::get_agent_root()?.join("config.toml"))
    }

    /// Load the optional user configuration from the agent's home directory.
    pub fn load() -> Result<Self, ConfigError> {
        let path = Self::path().map_err(|error| ConfigError::Message(error.to_string()))?;
        Self::load_from(path)
    }

    /// Load an optional TOML file, then apply environment overrides.
    pub fn load_from(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        Config::builder()
            .add_source(File::from(path.as_ref()).required(false))
            .add_source(
                Environment::with_prefix("SDK")
                    .prefix_separator("__")
                    .separator("__"),
            )
            .add_source(
                Environment::with_prefix("BARQ")
                    .prefix_separator("__")
                    .separator("__"),
            )
            .build()?
            .try_deserialize()
    }

    pub fn save(&self) -> Result<(), std::io::Error> {
        let path = Self::path()?;
        let contents = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        let temporary = path.with_extension("toml.tmp");
        fs::write(&temporary, contents)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&temporary, fs::Permissions::from_mode(0o600))?;
        }
        fs::rename(temporary, path)
    }
}

#[derive(Clone, Deserialize, serde::Serialize)]
pub struct ModelConfig {
    pub provider: ProviderId,
    pub model: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn disabled_telemetry_loads_from_environment_without_an_endpoint() {
        let config: AppConfig = Config::builder()
            .add_source(
                Environment::with_prefix("SDK")
                    .prefix_separator("__")
                    .separator("__")
                    .source(Some(HashMap::from([(
                        "SDK__OPENTELEMETRY__ENABLED".into(),
                        "false".into(),
                    )]))),
            )
            .build()
            .unwrap()
            .try_deserialize()
            .unwrap();

        assert!(!config.opentelemetry.enabled);
        assert!(config.opentelemetry.endpoint.is_empty());
        assert!(
            crate::telemetry::init(config.opentelemetry)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn barq_environment_overrides_legacy_sdk_environment() {
        let config: AppConfig = Config::builder()
            .add_source(
                Environment::with_prefix("SDK")
                    .prefix_separator("__")
                    .separator("__")
                    .source(Some(HashMap::from([(
                        "SDK__OPENTELEMETRY__ENABLED".into(),
                        "false".into(),
                    )]))),
            )
            .add_source(
                Environment::with_prefix("BARQ")
                    .prefix_separator("__")
                    .separator("__")
                    .source(Some(HashMap::from([(
                        "BARQ__OPENTELEMETRY__ENABLED".into(),
                        "true".into(),
                    )]))),
            )
            .build()
            .unwrap()
            .try_deserialize()
            .unwrap();

        assert!(config.opentelemetry.enabled);
    }

    #[test]
    fn disabled_telemetry_loads_from_toml_without_an_endpoint() {
        for settings in [
            "",
            "[opentelemetry]\nenabled = false",
            "[opentelemetry]\nenabled = false\nendpoint = ''",
        ] {
            let config: AppConfig = Config::builder()
                .add_source(File::from_str(settings, config::FileFormat::Toml))
                .build()
                .unwrap()
                .try_deserialize()
                .unwrap();

            assert!(!config.opentelemetry.enabled);
            assert!(
                crate::telemetry::init(config.opentelemetry)
                    .unwrap()
                    .is_none()
            );
        }
    }
}
