//! Subset of CPython 3.14 `argparse` with identical parsing, usage, help and error text.

mod env;
mod help;
mod model;
mod nargs;
pub mod num;
mod option;
mod parse;
pub mod repr;
pub mod textwrap;
mod theme;
pub mod url;

pub use env::{can_colorize, terminal_columns};
pub use model::{Arg, ConvertError, Exit, GroupId, MutexId, Namespace, Parser, Value};
