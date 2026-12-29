//! `valet`: the command-line entry point.

use std::io::IsTerminal;
use std::path::PathBuf;
use std::process::ExitCode;

use tracing_subscriber::EnvFilter;
use valet_proxy::config::LogFormat;
use valet_proxy::{AppState, config, init, key, token};

const USAGE: &str = "usage: valet [--config <path>]
       valet init [--git [--push <owner>/<repo>]] [--openrouter] [--config <path>]
       valet token new <name>

Commands:
  (none)            run the proxy
  init              write a first config, for waos: --git for the git relay to
                    github.com, --openrouter for inference, or both. Never changes an
                    existing file; prints each token once, with the settings to paste.
                    --push lets the git client push to that repository on github.com
                    with a token valet holds, in a file init names but never writes
  token new <name>  make a proxy token for a client called <name>; prints the token
                    once and the [[client]] block to add to valet.toml

Options:
  --config <path>   config file (default: ~/.config/valet/valet.toml)
  -h, --help        show this help
  -V, --version     show the version";

/// Parsed command line.
enum Command {
    Help,
    Version,
    Serve {
        config: Option<PathBuf>,
    },
    TokenNew {
        name: String,
    },
    Init {
        services: init::Services,
        config: Option<PathBuf>,
    },
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Command, String> {
    let mut config = None;
    let mut first = true;
    while let Some(arg) = args.next() {
        if first && arg == "token" {
            return parse_token_args(args);
        }
        if first && arg == "init" {
            return parse_init_args(args);
        }
        first = false;
        match arg.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "-V" | "--version" => return Ok(Command::Version),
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

fn parse_init_args(mut args: impl Iterator<Item = String>) -> Result<Command, String> {
    let mut services = init::Services {
        git: false,
        openrouter: false,
        push: None,
    };
    let mut config = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "--git" => services.git = true,
            "--openrouter" => services.openrouter = true,
            "--push" => {
                let repo = args.next().ok_or("--push needs owner/repo")?;
                services.push = Some(repo);
            }
            "--config" => {
                let path = args.next().ok_or("--config needs a path")?;
                config = Some(PathBuf::from(path));
            }
            other => {
                if let Some(path) = other.strip_prefix("--config=") {
                    config = Some(PathBuf::from(path));
                } else if let Some(repo) = other.strip_prefix("--push=") {
                    services.push = Some(repo.to_owned());
                } else {
                    return Err(format!("unknown init argument {other:?}\n\n{USAGE}"));
                }
            }
        }
    }
    if !services.git && !services.openrouter {
        return Err(format!(
            "init needs --git, --openrouter or both, for the services to set up\n\n{USAGE}"
        ));
    }
    if let Some(repo) = &services.push {
        if !services.git {
            return Err(format!("--push needs --git\n\n{USAGE}"));
        }
        init::check_push(repo).map_err(|e| format!("{e}\n\n{USAGE}"))?;
    }
    Ok(Command::Init { services, config })
}

/// `valet init` (F27, D50): write the file, and only then print the tokens.
fn init_config(services: init::Services, config: Option<PathBuf>) -> Result<(), String> {
    let explicit = config.is_some();
    let path = match config {
        Some(p) => init::absolute(p)?,
        None => default_config_path()?,
    };
    let plan = init::plan(&services, &path, explicit);
    init::write(&path, &plan)?;
    print!("{}", plan.message);
    Ok(())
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
        Command::Version => {
            println!("valet {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Command::TokenNew { name } => {
            token_new(&name);
            return Ok(());
        }
        Command::Init { services, config } => return init_config(services, config),
        Command::Serve { config } => config,
    };
    let path = match config_arg {
        Some(p) => p,
        None => default_config_path()?,
    };
    let config = config::load(&path).map_err(|e| match &e {
        config::ConfigError::Read { source, .. }
            if source.kind() == std::io::ErrorKind::NotFound =>
        {
            format!("{e}\nTo write a first one, run valet init (see valet --help).")
        }
        _ => e.to_string(),
    })?;
    // After the config (plan choice 6): the format is in it. Errors before this point
    // go to stderr as plain text.
    init_logging(config.log.format);
    // Fail closed (S10): [upstream] without its key stops startup.
    let key = key::load_optional(config.upstream.as_ref()).map_err(|e| e.to_string())?;
    // And without a git host's token that the config names (D58).
    let credentials = valet_proxy::git::credential::Credentials::load(config.git.as_ref())
        .map_err(|e| e.to_string())?;
    let credential_count = credentials.len();

    let address = config.listen[0].address;
    let clients = config.client.len();
    let origins = config.cors.origins.len();
    let services = config.services();
    // Before listening: without CA certificates, valet stops here with a message (#46).
    let state = AppState::new(config, key, credentials)?;
    let listener = tokio::net::TcpListener::bind(address)
        .await
        .map_err(|e| format!("cannot listen on {address}: {e}"))?;
    tracing::info!(
        %address,
        config = %path.display(),
        clients,
        credentials = credential_count,
        origins,
        services,
        "valet listening",
    );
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

/// On SIGHUP, reload the config file and the key (F18, D36):
/// [`AppState::reload_from_file`], which logs the outcome; a failed load changes nothing.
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
            let _ = state.reload_from_file(&path);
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
