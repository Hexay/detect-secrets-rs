//! Text-mode output.

use std::borrow::Cow;

/// Python's text files and standard output end lines with `\r\n` on Windows.
pub fn native_newlines(text: &str) -> Cow<'_, str> {
    if cfg!(windows) { text.replace('\n', "\r\n").into() } else { text.into() }
}

/// `print(...)`.
#[macro_export]
macro_rules! outln {
    ($($arg:tt)*) => {
        print!("{}", $crate::output::native_newlines(&(format!($($arg)*) + "\n")))
    };
}
