use detect_secrets::cli::args::Program;
use detect_secrets::{cli, hook};

fn main() {
    std::process::exit(cli::run(Program::Hook, hook::main));
}
