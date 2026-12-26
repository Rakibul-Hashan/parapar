use anyhow::{bail, Context, Result};
use parapar::config::{Config, PairingCode, Role, DEFAULT_PORT};
use parapar::geometry::Side;
use std::io::Write;
use std::path::{Path, PathBuf};

const HELP: &str = "\
Parapar: share one mouse, keyboard and clipboard between PCs

Usage: parapar [setup] [--config FILE]

  parapar          Start (runs setup the first time)
  parapar setup    Set up this computer again
  --config FILE    Use another settings file
  --version        Show the version

Hotkeys on the host (hold Ctrl+Alt+Shift):
  Arrow key        Switch to the computer on that side
  Backspace        Return to the host
  L                Lock or unlock the pointer to the current screen
";

fn main() {
    if let Err(error) = run() {
        eprintln!("Error: {error:#}");
        // Started by double-click, the window would close before anyone could read this.
        let _ = ask("Press Enter to close");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let mut path: Option<PathBuf> = None;
    let mut setup_requested = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "setup" => setup_requested = true,
            "--config" => path = Some(args.next().context("--config needs a file name")?.into()),
            "--version" | "-V" => {
                println!("parapar {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--help" | "-h" => {
                print!("{HELP}");
                return Ok(());
            }
            other => bail!("unknown option {other}; see --help"),
        }
    }
    let path = path.map_or_else(Config::default_path, Ok)?;
    let config = if setup_requested || !path.exists() { setup(&path)? } else { Config::load(&path)? };
    println!("Parapar {} | {} | settings: {}", env!("CARGO_PKG_VERSION"), config.name, path.display());
    start(config)
}

fn ask(question: &str) -> Result<String> {
    print!("{question}: ");
    std::io::stdout().flush()?;
    let mut line = String::new();
    if std::io::stdin().read_line(&mut line)? == 0 {
        bail!("no input");
    }
    Ok(line.trim().to_owned())
}

fn choose<T: Copy>(question: &str, options: &[(&str, T)]) -> Result<T> {
    println!("\n{question}");
    for (i, (label, _)) in options.iter().enumerate() {
        println!("  {}. {label}", i + 1);
    }
    loop {
        let number = ask("Number")?.parse::<usize>().unwrap_or(0);
        if let Some((_, value)) = number.checked_sub(1).and_then(|i| options.get(i)) {
            return Ok(*value);
        }
    }
}

fn setup(path: &Path) -> Result<Config> {
    println!("Parapar setup");
    let role = choose(
        "What is this computer?",
        &[
            ("Host: the mouse and keyboard are plugged in here", Role::Host),
            ("Peer: it will be controlled from the host", Role::Peer),
        ],
    )?;
    let name = hostname::get()?.to_string_lossy().into_owned();
    let mut config = Config {
        role,
        name,
        pairing_code: PairingCode::generate()?,
        port: DEFAULT_PORT,
        sync_clipboard: true,
        side: None,
        host_address: None,
    };
    match role {
        Role::Host => {
            println!("\nPairing code: {}\nType it on every other computer. Keep it private.", config.pairing_code);
        }
        Role::Peer => {
            config.pairing_code = loop {
                match PairingCode::try_from(ask("\nPairing code shown on the host")?) {
                    Ok(code) => break code,
                    Err(error) => println!("{error}"),
                }
            };
            config.side = Some(choose(
                "Where is this computer, seen from the host?",
                &[("Left", Side::Left), ("Right", Side::Right), ("Above", Side::Top), ("Below", Side::Bottom)],
            )?);
            let address = ask("\nHost IP address (press Enter to find it automatically)")?;
            config.host_address = (!address.is_empty()).then_some(address);
        }
    }
    config.save(path)?;
    println!();
    Ok(config)
}

#[cfg(windows)]
fn start(config: Config) -> Result<()> {
    use parapar::{host::Host, net, peer::Peer, platform::windows::WindowsPlatform};
    use std::net::{Ipv4Addr, TcpListener};
    use std::sync::Arc;

    let platform = Arc::new(WindowsPlatform::new());
    let key = config.pairing_code.key();
    match config.role {
        Role::Host => {
            let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, config.port))
                .with_context(|| format!("cannot use port {}; is Parapar already running?", config.port))?;
            println!("Pairing code: {}\nWaiting for peers on port {}", config.pairing_code, config.port);
            let port = config.port;
            std::thread::spawn(move || {
                if let Err(error) = net::answer_discovery(port) {
                    println!("Automatic discovery is off: {error}");
                }
            });
            let host = Host::new(config.name, key, config.sync_clipboard, platform.clone());
            let server = host.clone();
            std::thread::spawn(move || server.serve(listener));
            platform.capture(Box::new(move |event| host.handle(event)))
        }
        Role::Peer => Peer {
            name: config.name,
            key,
            side: config.side.context("`side` is missing from the settings")?,
            port: config.port,
            host_address: config.host_address,
            sync_clipboard: config.sync_clipboard,
            platform,
        }
        .run(),
    }
}

#[cfg(not(windows))]
fn start(_: Config) -> Result<()> {
    bail!("this version supports Windows only")
}
