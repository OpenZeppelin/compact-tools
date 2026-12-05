//! `compact-builder`: compiles like `compact-compiler`, then assembles `dist/`.

#![forbid(unsafe_code)]

use std::io;
use std::process::ExitCode;

use compact_build::cli;
use compact_build::env::Env;
use compact_build::ui::Ui;

fn main() -> ExitCode {
    let env = Env::from_process();
    let cwd = std::env::current_dir();
    let mut stdout = io::stdout();
    // Unbuffered, so these lines keep their order against a child's inherited stderr.
    let mut stderr = io::stderr();
    let mut ui = Ui::terminal(&mut stdout, &mut stderr, &env);
    let code = cli::compact_builder(std::env::args_os().skip(1).collect(), &env, cwd, &mut ui);
    ui.flush();
    ExitCode::from(code)
}
