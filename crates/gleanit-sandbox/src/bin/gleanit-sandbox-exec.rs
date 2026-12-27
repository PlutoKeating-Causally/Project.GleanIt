#![forbid(unsafe_code)]

fn main() -> std::process::ExitCode {
    gleanit_sandbox::exec_cli::run(std::env::args().skip(1).collect())
}
