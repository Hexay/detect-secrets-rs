//! `detect_secrets.audit`.

use crate::cli::Session;
use crate::cli::args::Args;
use crate::crash::{Result, crash};

pub fn run(_args: &Args, _session: Session) -> Result<()> {
    crash("audit is not implemented yet")
}
