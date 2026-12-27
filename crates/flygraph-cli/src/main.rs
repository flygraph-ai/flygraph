#![forbid(unsafe_code)]

mod args;
mod batch;
mod clock;
mod emit;
mod fail;
mod json;
mod run;

fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(run::main_exit())
}
