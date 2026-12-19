//! `key = value` configuration. `#` starts a comment.

use std::{fs, io, path::Path, str::FromStr};

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// Initial window size in points, not pixels.
    pub width: u32,
    pub height: u32,
    pub vsync: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
            vsync: true,
        }
    }
}

impl Config {
    /// Loads a file. A missing file gives the defaults; anything else wrong is an error.
    pub fn load(path: &Path) -> Result<Self, String> {
        match fs::read_to_string(path) {
            Ok(text) => Self::parse(&text).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let mut config = Self::default();
        for (index, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            config
                .set(line)
                .map_err(|e| format!("line {}: {e}", index + 1))?;
        }
        Ok(config)
    }

    fn set(&mut self, line: &str) -> Result<(), String> {
        let (key, value) = line.split_once('=').ok_or("expected `key = value`")?;
        let (key, value) = (key.trim(), value.trim());
        match key {
            "width" => self.width = window_size(key, value)?,
            "height" => self.height = window_size(key, value)?,
            "vsync" => self.vsync = number(key, value)?,
            _ => return Err(format!("unknown key `{key}`")),
        }
        Ok(())
    }
}

fn number<T: FromStr>(key: &str, value: &str) -> Result<T, String> {
    value
        .parse()
        .map_err(|_| format!("invalid value `{value}` for `{key}`"))
}

fn window_size(key: &str, value: &str) -> Result<u32, String> {
    match number(key, value)? {
        size @ 64..=8192 => Ok(size),
        _ => Err(format!("`{key}` must be between 64 and 8192")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_values_comments_and_blanks() {
        let config = Config::parse("# hi\n\nwidth = 800 # points\nvsync=false\n").unwrap();
        let expected = Config {
            width: 800,
            vsync: false,
            ..Config::default()
        };
        assert_eq!(config, expected);
    }

    #[test]
    fn reports_the_offending_line() {
        for (text, message) in [
            ("width = 800\nwdith = 1", "line 2: unknown key `wdith`"),
            ("vsync = yes", "line 1: invalid value `yes` for `vsync`"),
            ("height = 0", "line 1: `height` must be between 64 and 8192"),
            ("height", "line 1: expected `key = value`"),
        ] {
            assert_eq!(Config::parse(text).unwrap_err(), message);
        }
    }
}
