//! Application settings loaded from TOML and environment variables.

use crate::config::{
    opentelemetry::OpenTelemetryConfig,
    provider::{ProviderId, ProvidersConfig},
};
use config::{Config, ConfigError, Environment, File};
use serde::Deserialize;
use std::path::Path;

pub mod home;
pub mod opentelemetry;
pub mod provider;

#[derive(Clone, Default, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub opentelemetry: OpenTelemetryConfig,
    #[serde(default)]
    pub provider: ProvidersConfig,
    pub model: Option<ModelConfig>,
}

impl AppConfig {
    /// Load an optional `config.toml` in the current working directory.
    pub fn load() -> Result<Self, ConfigError> {
        Self::load_from("config.toml")
    }

    /// Load an optional TOML file, then apply `SDK__` environment overrides.
    pub fn load_from(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        Config::builder()
            .add_source(File::from(path.as_ref()).required(false))
            .add_source(
                Environment::with_prefix("SDK")
                    .prefix_separator("__")
                    .separator("__"),
            )
            .build()?
            .try_deserialize()
    }
}

#[derive(Clone, Deserialize)]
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
