//! Bit-exact port of Yelp detect-secrets 1.5.0.

mod audit;
mod baseline;
pub mod cli;
mod collection;
mod color;
pub mod console;
mod crash;
mod driver;
mod files;
mod filetype;
mod filters;
pub mod hook;
mod lazy_regex;
mod log;
mod plugins;
mod scan;
mod secret;
mod settings;
mod snippet;
mod upgrade;
mod verify;
