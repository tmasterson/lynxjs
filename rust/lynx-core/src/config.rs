// Copyright 1997-2013, 2014 Thomas E. Dickey
// Copyright (C) 1995 University of Kansas.
//
// This file is part of Lynx, a text-based WWW browser.
// Lynx is free software, distributed under the GNU General Public License,
// version 2. See the repository's COPYING and COPYHEADER files.
// SPDX-License-Identifier: GPL-2.0-only

use std::fs;
use std::path::Path;

use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeConfig {
    pub javascript_enabled: bool,
    pub javascript_network_enabled: bool,
    pub javascript_memory_limit_bytes: usize,
    pub javascript_timeout_ms: u64,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            javascript_enabled: false,
            javascript_network_enabled: false,
            javascript_memory_limit_bytes: 16 * 1024 * 1024,
            javascript_timeout_ms: 250,
        }
    }
}

impl RuntimeConfig {
    pub fn apply_lynx_cfg(&mut self, input: &str) -> Result<(), ConfigError> {
        for raw_line in input.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            let Some((name, value)) = line.split_once(':') else {
                continue;
            };
            if name.eq_ignore_ascii_case("JAVASCRIPT")
                || name.eq_ignore_ascii_case("JAVASCRIPT_NETWORK")
            {
                let enabled =
                    parse_lynx_boolean(value).ok_or_else(|| ConfigError::InvalidBoolean {
                        name: name.to_owned(),
                        value: value.to_owned(),
                    })?;
                if name.eq_ignore_ascii_case("JAVASCRIPT") {
                    self.javascript_enabled = enabled;
                } else {
                    self.javascript_network_enabled = enabled;
                }
            }
        }

        Ok(())
    }

    pub fn load_lynx_cfg(&mut self, path: &Path) -> Result<(), ConfigError> {
        self.apply_lynx_cfg(&fs::read_to_string(path)?)
    }

    pub fn apply_user_config(&mut self, input: &str) -> Result<(), ConfigError> {
        for raw_line in input.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            let Some((name, value)) = line.split_once('=') else {
                continue;
            };
            if name.trim().eq_ignore_ascii_case("javascript")
                || name.trim().eq_ignore_ascii_case("javascript_network")
            {
                let enabled =
                    parse_lynx_boolean(value).ok_or_else(|| ConfigError::InvalidBoolean {
                        name: name.trim().to_owned(),
                        value: value.to_owned(),
                    })?;
                if name.trim().eq_ignore_ascii_case("javascript") {
                    self.javascript_enabled = enabled;
                } else {
                    self.javascript_network_enabled = enabled;
                }
            }
        }

        Ok(())
    }

    pub fn load_user_config(&mut self, path: &Path) -> Result<(), ConfigError> {
        self.apply_user_config(&fs::read_to_string(path)?)
    }

    pub fn apply_javascript_environment(&mut self, value: Option<&str>) -> Result<(), ConfigError> {
        if let Some(value) = value {
            self.javascript_enabled =
                parse_lynx_boolean(value).ok_or_else(|| ConfigError::InvalidBoolean {
                    name: "LYNX_RUST_JAVASCRIPT".to_owned(),
                    value: value.to_owned(),
                })?;
        }

        Ok(())
    }

    pub fn apply_javascript_network_environment(
        &mut self,
        value: Option<&str>,
    ) -> Result<(), ConfigError> {
        if let Some(value) = value {
            self.javascript_network_enabled =
                parse_lynx_boolean(value).ok_or_else(|| ConfigError::InvalidBoolean {
                    name: "LYNX_RUST_JAVASCRIPT_NETWORK".to_owned(),
                    value: value.to_owned(),
                })?;
        }

        Ok(())
    }
}

fn parse_lynx_boolean(value: &str) -> Option<bool> {
    match value.trim().to_ascii_uppercase().as_str() {
        "TRUE" | "ON" | "YES" | "1" => Some(true),
        "FALSE" | "OFF" | "NO" | "0" => Some(false),
        _ => None,
    }
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("invalid boolean value for {name}: {value}")]
    InvalidBoolean { name: String, value: String },
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

#[cfg(test)]
mod tests {
    use super::RuntimeConfig;

    #[test]
    fn javascript_is_opt_in() {
        let config = RuntimeConfig::default();
        assert!(!config.javascript_enabled);
        assert!(!config.javascript_network_enabled);
    }

    #[test]
    fn site_configuration_can_enable_javascript() {
        let mut config = RuntimeConfig::default();
        config.apply_lynx_cfg("JAVASCRIPT:TRUE").unwrap();

        assert!(config.javascript_enabled);
    }

    #[test]
    fn later_configuration_sources_override_earlier_ones() {
        let mut config = RuntimeConfig::default();
        config.apply_lynx_cfg("JAVASCRIPT:TRUE").unwrap();
        config.apply_user_config("javascript=off").unwrap();
        config.apply_javascript_environment(Some("yes")).unwrap();

        assert!(config.javascript_enabled);
    }

    #[test]
    fn network_script_configuration_uses_the_same_precedence() {
        let mut config = RuntimeConfig::default();
        config.apply_lynx_cfg("JAVASCRIPT_NETWORK:TRUE").unwrap();
        config.apply_user_config("javascript_network=off").unwrap();
        config
            .apply_javascript_network_environment(Some("yes"))
            .unwrap();

        assert!(config.javascript_network_enabled);
    }
}
