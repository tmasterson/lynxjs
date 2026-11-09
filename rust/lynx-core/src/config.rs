use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeConfig {
    pub javascript_enabled: bool,
    pub javascript_memory_limit_bytes: usize,
    pub javascript_timeout_ms: u64,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            javascript_enabled: false,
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

            if name.eq_ignore_ascii_case("JAVASCRIPT") {
                self.javascript_enabled =
                    parse_lynx_boolean(value).ok_or_else(|| ConfigError::InvalidBoolean {
                        name: name.to_owned(),
                        value: value.to_owned(),
                    })?;
            }
        }

        fn parse_lynx_boolean(value: &str) -> Option<bool> {
            match value.trim().to_ascii_uppercase().as_str() {
                "TRUE" | "ON" | "YES" | "1" => Some(true),
                "FALSE" | "OFF" | "NO" | "0" => Some(false),
                _ => None,
            }
        }

        Ok(())
    }
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("invalid boolean value for {name}: {value}")]
    InvalidBoolean { name: String, value: String },
}

#[cfg(test)]
mod tests {
    use super::RuntimeConfig;

    #[test]
    fn javascript_is_opt_in() {
        assert!(!RuntimeConfig::default().javascript_enabled);
    }

    #[test]
    fn site_configuration_can_enable_javascript() {
        let mut config = RuntimeConfig::default();
        config.apply_lynx_cfg("JAVASCRIPT:TRUE").unwrap();

        assert!(config.javascript_enabled);
    }
}
