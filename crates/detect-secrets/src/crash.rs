//! Early termination: upstream either exits deliberately or dies with a traceback.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// An exception upstream does not catch: exit code 1, traceback on stderr.
    Crash(String),
    /// `KeyError`, which callers may translate into an "invalid baseline" message.
    KeyError(String),
    /// `argparse.ArgumentTypeError` from a post-processor: usage, message, exit code 1.
    Argument(String),
    /// The configuration names Python code, which only upstream can run.
    NeedsPython(String),
    /// The message has already been printed.
    Exit(i32),
}

pub type Result<T> = std::result::Result<T, Stop>;

pub fn crash<T>(message: impl Into<String>) -> Result<T> {
    Err(Stop::Crash(message.into()))
}

pub fn key_error(key: &str) -> Stop {
    Stop::KeyError(key.to_owned())
}

impl Stop {
    /// Prints what is left to say and returns the process exit code.
    pub fn report(&self) -> i32 {
        match self {
            Stop::Crash(message) | Stop::Argument(message) | Stop::NeedsPython(message) => eprintln!("{message}"),
            Stop::KeyError(key) => eprintln!("KeyError: {}", pycompat::text::repr(key)),
            Stop::Exit(code) => return *code,
        }
        1
    }
}
