//! The binary `amiscara-writer`; everything it does is in the library.

use std::io;
use std::process::ExitCode;

fn main() -> ExitCode {
    ExitCode::from(writer_cli::run(
        std::env::args_os(),
        &mut io::stdout().lock(),
        &mut io::stderr().lock(),
    ))
}
