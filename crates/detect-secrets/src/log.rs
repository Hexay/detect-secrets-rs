//! The `detect-secrets` logger: `[module]<TAB>LEVEL<TAB>message` on stderr.

use std::sync::atomic::{AtomicU8, Ordering};

static VERBOSITY: AtomicU8 = AtomicU8::new(0);

pub fn set_verbosity(level: u8) {
    VERBOSITY.store(level.min(2), Ordering::Relaxed);
}

pub fn is_info() -> bool {
    VERBOSITY.load(Ordering::Relaxed) >= 1
}

pub fn is_debug() -> bool {
    VERBOSITY.load(Ordering::Relaxed) >= 2
}

pub fn error(module: &str, message: &str) {
    eprintln!("[{module}]\tERROR\t{message}");
}

pub fn warning(module: &str, message: &str) {
    if is_info() {
        eprintln!("[{module}]\tWARNING\t{message}");
    }
}

pub fn info(module: &str, message: impl FnOnce() -> String) {
    if is_info() {
        eprintln!("[{module}]\tINFO\t{}", message());
    }
}

pub fn debug(module: &str, message: impl FnOnce() -> String) {
    if is_debug() {
        eprintln!("[{module}]\tDEBUG\t{}", message());
    }
}
