//! Leveled logging to stderr, with the seconds since the first message.

use std::fmt::Arguments;
use std::sync::OnceLock;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Error,
    Warn,
    Info,
}

static START: OnceLock<Instant> = OnceLock::new();

#[doc(hidden)]
pub fn write(level: Level, args: Arguments) {
    let start = START.get_or_init(Instant::now);
    let name = match level {
        Level::Error => "ERROR",
        Level::Warn => "WARN ",
        Level::Info => "INFO ",
    };
    eprintln!("{:9.3} {name} {args}", start.elapsed().as_secs_f64());
}

#[macro_export]
macro_rules! error { ($($a:tt)*) => { $crate::log::write($crate::log::Level::Error, format_args!($($a)*)) }; }
#[macro_export]
macro_rules! warn { ($($a:tt)*) => { $crate::log::write($crate::log::Level::Warn, format_args!($($a)*)) }; }
#[macro_export]
macro_rules! info { ($($a:tt)*) => { $crate::log::write($crate::log::Level::Info, format_args!($($a)*)) }; }
