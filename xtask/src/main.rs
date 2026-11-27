mod upstream;
mod validate;

use std::process::ExitCode;

const USAGE: &str = "usage: cargo run -p xtask -- <command>

commands:
  validate-manifest   check manifest/manifest.json and manifest/compat.json
  upstream [--dry-run] [--json] [--write]
                      compare the manifest with upstream releases";

fn main() -> ExitCode {
    let command = std::env::args().nth(1);
    match command.as_deref() {
        Some("validate-manifest") => match validate::run() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("validate-manifest: {error}");
                ExitCode::FAILURE
            }
        },
        Some("upstream") => {
            let args: Vec<String> = std::env::args().skip(2).collect();
            match upstream::run(&args) {
                Ok(code) => code,
                Err(error) => {
                    eprintln!("upstream: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::FAILURE
        }
    }
}
