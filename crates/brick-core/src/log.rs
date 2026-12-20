//! Leveled logging to stderr. Set `BS_LOG` to `error`, `warn`, `info` (default) or `debug`.

use std::fmt::Arguments;
use std::sync::OnceLock;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Error,
    Warn,
    Info,
    Debug,
}

struct Logger {
    max: Level,
    start: Instant,
}

static LOGGER: OnceLock<Logger> = OnceLock::new();

fn parse_level(text: &str) -> Option<Level> {
    match text {
        "error" => Some(Level::Error),
        "warn" => Some(Level::Warn),
        "info" => Some(Level::Info),
        "debug" => Some(Level::Debug),
        _ => None,
    }
}

#[doc(hidden)]
pub fn write(level: Level, args: Arguments) {
    let logger = LOGGER.get_or_init(|| Logger {
        max: std::env::var("BS_LOG")
            .ok()
            .and_then(|v| parse_level(&v))
            .unwrap_or(Level::Info),
        start: Instant::now(),
    });
    if level <= logger.max {
        let name = match level {
            Level::Error => "ERROR",
            Level::Warn => "WARN ",
            Level::Info => "INFO ",
            Level::Debug => "DEBUG",
        };
        eprintln!("{:9.3} {name} {args}", logger.start.elapsed().as_secs_f64());
    }
}

#[macro_export]
macro_rules! error { ($($a:tt)*) => { $crate::log::write($crate::log::Level::Error, format_args!($($a)*)) }; }
#[macro_export]
macro_rules! warn { ($($a:tt)*) => { $crate::log::write($crate::log::Level::Warn, format_args!($($a)*)) }; }
#[macro_export]
macro_rules! info { ($($a:tt)*) => { $crate::log::write($crate::log::Level::Info, format_args!($($a)*)) }; }
#[macro_export]
macro_rules! debug { ($($a:tt)*) => { $crate::log::write($crate::log::Level::Debug, format_args!($($a)*)) }; }
