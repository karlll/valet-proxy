//! `valet`: the command-line entry point.

use std::io::IsTerminal;
use std::path::PathBuf;
use std::process::ExitCode;

use tracing_subscriber::EnvFilter;
use valet_proxy::config::LogFormat;
use valet_proxy::{AppState, config, key, token};

const USAGE: &str = "usage: valet [--config <path>]
       valet token new <name>

Commands:
  (none)            run the proxy
  token new <name>  make a proxy token for a client called <name>; prints the token
                    once and the [[client]] block to add to valet.toml

Options:
  --config <path>   config file (default: ~/.config/valet/valet.toml)
  -h, --help        show this help";

/// Parsed command line.
enum Command {
    Help,
    Serve { config: Option<PathBuf> },
    TokenNew { name: String },
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Command, String> {
    let mut config = None;
    let mut first = true;
    while let Some(arg) = args.next() {
        if first && arg == "token" {
            return parse_token_args(args);
        }
        first = false;
        match arg.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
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
    Ok(Command::Serve { config })
}

fn parse_token_args(mut args: impl Iterator<Item = String>) -> Result<Command, String> {
    match args.next().as_deref() {
        Some("new") => {}
        Some("-h" | "--help") => return Ok(Command::Help),
        Some(other) => return Err(format!("unknown token command {other:?}\n\n{USAGE}")),
        None => return Err(format!("token needs a command\n\n{USAGE}")),
    }
    let name = args
        .next()
        .ok_or_else(|| format!("token new needs a client name\n\n{USAGE}"))?;
    if name.trim().is_empty() {
        return Err("the client name must not be empty".into());
    }
    if let Some(extra) = args.next() {
        return Err(format!(
            "unexpected argument {extra:?}; quote a name that has spaces"
        ));
    }
    Ok(Command::TokenNew { name })
}

/// `valet token new <name>` (D23): everything goes to stdout, nothing to the log, and
/// no config file is read or written.
fn token_new(name: &str) {
    let token = token::generate();
    let quoted = toml::Value::String(name.to_owned()).to_string();
    println!(
        "New token for {quoted}. It is shown only once; valet stores only its hash.\n\n    \
         {token}\n\nAdd this to valet.toml and restart valet (or send it SIGHUP):\n\n{}",
        token::client_block(name, &token).trim_end()
    );
}

fn default_config_path() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .ok_or("HOME is not set; pass --config <path>")?;
    Ok(PathBuf::from(home).join(".config/valet/valet.toml"))
}

async fn run() -> Result<(), String> {
    let config_arg = match parse_args(std::env::args().skip(1))? {
        Command::Help => {
            println!("{USAGE}");
            return Ok(());
        }
        Command::TokenNew { name } => {
            token_new(&name);
            return Ok(());
        }
        Command::Serve { config } => config,
    };
    let path = match config_arg {
        Some(p) => p,
        None => default_config_path()?,
    };
    let config = config::load(&path).map_err(|e| e.to_string())?;
    // After the config (plan choice 6): the format is in it. Errors before this point
    // go to stderr as plain text.
    init_logging(config.log.format);
    // Fail closed (S10): no key, no proxy.
    let key = key::load(&config.upstream).map_err(|e| e.to_string())?;

    let address = config.listen[0].address;
    let listener = tokio::net::TcpListener::bind(address)
        .await
        .map_err(|e| format!("cannot listen on {address}: {e}"))?;
    tracing::info!(
        %address,
        config = %path.display(),
        clients = config.client.len(),
        origins = config.cors.origins.len(),
        "valet listening",
    );
    let state = AppState::new(config, key);
    // Installed before serving, so a SIGHUP from now on reloads instead of ending valet.
    let reloads = spawn_reload_on_sighup(path, state.clone())?;
    let app = valet_proxy::app(state);
    let served = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .map_err(|e| format!("server error: {e}"));
    // The reload task stops with the server.
    if let Some(task) = reloads {
        task.abort();
    }
    served
}

/// On SIGHUP, load the config file and the key as at startup and swap them in (F18,
/// D36). A failed load changes nothing; its error is the startup error text, which
/// names the file and the key but never holds key material (S1).
#[cfg(unix)]
fn spawn_reload_on_sighup(
    path: PathBuf,
    state: AppState,
) -> Result<Option<tokio::task::JoinHandle<()>>, String> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut hups =
        signal(SignalKind::hangup()).map_err(|e| format!("cannot listen for SIGHUP: {e}"))?;
    Ok(Some(tokio::spawn(async move {
        while hups.recv().await.is_some() {
            reload(&path, &state);
        }
    })))
}

#[cfg(not(unix))]
fn spawn_reload_on_sighup(
    _path: PathBuf,
    _state: AppState,
) -> Result<Option<tokio::task::JoinHandle<()>>, String> {
    Ok(None)
}

#[cfg(unix)]
fn reload(path: &std::path::Path, state: &AppState) {
    let loaded = config::load(path)
        .map_err(|e| e.to_string())
        .and_then(|config| {
            let key = key::load(&config.upstream).map_err(|e| e.to_string())?;
            Ok((config, key))
        });
    match loaded {
        Ok((config, key)) => {
            let origins = config.cors.origins.len();
            let reloaded = state.reload(config, key);
            tracing::info!(
                config = %path.display(),
                clients = reloaded.clients,
                origins,
                "config reloaded",
            );
            for table in reloaded.needs_restart {
                let shown = if table == "listen" {
                    "[[listen]]"
                } else {
                    "[log]"
                };
                tracing::warn!(
                    table,
                    "a change to {shown} needs a restart; the running one stays",
                );
            }
        }
        Err(error) => {
            tracing::error!(%error, "reload failed; keeping the running config");
        }
    }
}

/// Resolve on Ctrl-C or SIGTERM.
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { () = ctrl_c => {}, () = term => {} }
    tracing::info!("shutting down");
}

/// Log to stderr in the configured format (D31); `RUST_LOG` sets the level.
fn init_logging(format: LogFormat) {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr);
    match format {
        LogFormat::Text => builder.with_ansi(std::io::stderr().is_terminal()).init(),
        LogFormat::Json => builder.json().flatten_event(true).with_ansi(false).init(),
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("valet: {message}");
            ExitCode::FAILURE
        }
    }
}
