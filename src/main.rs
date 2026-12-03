//! `valet`: the command-line entry point.

use std::path::PathBuf;
use std::process::ExitCode;

use valet_proxy::{config, key};

const USAGE: &str = "usage: valet [--config <path>]

Options:
  --config <path>   config file (default: ~/.config/valet/valet.toml)
  -h, --help        show this help";

/// Parsed command line.
struct Args {
    config: Option<PathBuf>,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Option<Args>, String> {
    let mut config = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--config" => {
                let path = args.next().ok_or("--config needs a path")?;
                config = Some(PathBuf::from(path));
            }
            other => {
                if let Some(path) = other.strip_prefix("--config=") {
                    config = Some(PathBuf::from(path));
                } else {
                    return Err(format!("unknown argument {other:?}"));
                }
            }
        }
    }
    Ok(Some(Args { config }))
}

fn default_config_path() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .ok_or("HOME is not set; pass --config <path>")?;
    Ok(PathBuf::from(home).join(".config/valet/valet.toml"))
}

fn run() -> Result<(), String> {
    let Some(args) = parse_args(std::env::args().skip(1))? else {
        println!("{USAGE}");
        return Ok(());
    };
    let path = match args.config {
        Some(p) => p,
        None => default_config_path()?,
    };
    let config = config::load(&path).map_err(|e| e.to_string())?;
    // Fail closed (S10): no key, no proxy.
    let _key = key::load(&config.upstream).map_err(|e| e.to_string())?;
    eprintln!(
        "valet: config {} and upstream key are valid ({} client(s), listen {})",
        path.display(),
        config.client.len(),
        config.listen[0].address
    );
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("valet: {message}");
            ExitCode::FAILURE
        }
    }
}
