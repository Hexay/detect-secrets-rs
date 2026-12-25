use detect_secrets::cli::args::Program;
use detect_secrets::{cli, console};

fn main() {
    std::process::exit(cli::run(Program::Console, console::main));
}
