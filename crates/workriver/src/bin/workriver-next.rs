//! `workriver-next`, the development build's executable (docs/design/next/page.md 21.3, A0),
//! built only with the feature `dev`.
//!
//! - `serve` on a prepared data directory, and `machine` beside it.
//!   The fake harness or the program for each adapter is chosen at seed time.
//! - `seed --data <dir> --profile empty|small|year|demo --seed <n>`: a new data directory with that
//!   profile of made-up records; prints what it wrote, with its time and size, as JSON.
//! - `open --data <dir> [--print] [--port N]`: the page's address with a one-time code, as the
//!   user (page.md 21.2 rule 2); `--port` names a forward's local port.
//! - `status --data <dir>`: what the sign-in page shows: whether the daemon serves, where.
//! - `host <dir>` and `--fake-harness`: the roles its sidecars and their harness play.
//!
//! `serve`, `machine` and `open` act as the user: only in a shell with `WORKRIVER_USER=1` and no
//! `WORKRIVER_TOKEN`; anything else is refused before anything is touched.
#![deny(unused_must_use, unused_variables)]

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use workriver::dev;

#[derive(Parser)]
#[command(name = "workriver-next", about = "The next model's development daemon and data generator")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    #[command(hide = true)]
    Machine {
        #[arg(long)]
        data: PathBuf,
        #[arg(long, default_value_t = 0)]
        port: u16,
    },
    /// Run the data service on a prepared directory.
    Serve {
        #[arg(long)]
        data: PathBuf,
        #[arg(long)]
        port: Option<u16>,
        /// Seed the in-memory facts of machines.md 7.3 for the page's tests.
        #[arg(long, hide = true)]
        seed_older: Option<String>,
    },
    /// Write a profile of made-up records into a new data directory.
    Seed {
        #[arg(long)]
        data: PathBuf,
        #[arg(long)]
        profile: String,
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// `NAME=PATH`: the harness NAME (codex, claude) is the program at PATH, run by its
        /// own adapter, in place of the fake (the real-model acceptance, docs/design/next/
        /// accept.md). Repeatable, once a harness.
        #[arg(long = "harness", value_name = "NAME=PATH")]
        harness: Vec<String>,
    },
    /// The page's address with a one-time code in it, as the user.
    Open {
        #[arg(long)]
        data: PathBuf,
        /// Print the address; without it the browser is opened on it.
        #[arg(long)]
        print: bool,
        /// The local port of a forward to name instead of the daemon's own.
        #[arg(long)]
        port: Option<u16>,
    },
    /// Whether the daemon serves the directory, and where: what the sign-in page shows.
    Status {
        #[arg(long)]
        data: PathBuf,
    },
    /// A sidecar with the fake adapter (started by the daemon), born holding its instance lock
    /// (`--lock-fd`, sidecar.md 2.2).
    #[command(hide = true)]
    Host {
        #[arg(long = "lock-fd")]
        lock_fd: Option<i32>,
        dir: PathBuf,
    },
}

/// The log, as `RUST_LOG` asks, without HTTP or WebSocket traces. A
/// request, answer or launch frame can carry a code or tokens (rule 2).
fn show(target: &str) -> bool {
    !["ureq", "hyper", "httparse", "tungstenite", "tokio_tungstenite"].iter().any(|prefix| target.starts_with(prefix))
}

fn log() {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;
    use tracing_subscriber::{EnvFilter, Layer, filter};
    let no_client = filter::filter_fn(|m| show(m.target()));
    let layer = tracing_subscriber::fmt::layer().with_writer(std::io::stderr).with_filter(EnvFilter::from_default_env()).with_filter(no_client);
    let _ = tracing_subscriber::registry().with(layer).try_init();
}

fn main() {
    log();
    if std::env::args().nth(1).as_deref() == Some("--fake-harness") {
        std::process::exit(dev::fake_harness());
    }
    let code = match Cli::parse().cmd {
        Cmd::Machine { data, port } => {
            // SAFETY: as for serve, before any thread starts.
            let start = unsafe { dev::serve::the_users_marker_consumed() }.and_then(|()| {
                let data = std::path::absolute(data)?;
                dev::where_seeded(&data)?;
                let machine = workriver::machine::Machine::open(&data, port)?;
                if data.join("measure").is_dir() {
                    machine.sidecars.gate(dev::measure::machine(&data));
                } else if tracing::enabled!(tracing::Level::DEBUG) {
                    machine.sidecars.gate(workriver::agents::sidecars::Gates {
                        output: Some(std::sync::Arc::new(|event| {
                            if event.starts_with("round ") { tracing::debug!("output {event}"); }
                        })),
                        ..Default::default()
                    });
                }
                // Local development tests the data service's agent API.
                // Forwarding a command through the machine is M6 in L3.
                machine.sidecars.agent_port.set(|data| match dev::user::daemon(data).map_err(|e| e.to_string())? {
                    dev::user::Daemon::Serving { port, .. } => Ok(port),
                    _ => Err("the data service is not serving".into()),
                }).unwrap();
                machine.run()
            });
            match start {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("{e:#}");
                    1
                }
            }
        }
        Cmd::Host { lock_fd, dir } => dev::host(&dir, lock_fd),
        // SAFETY: no other thread runs yet (the log starts none): the marker is checked and
        // removed before anything is started (rule 2 point 3).
        Cmd::Serve { data, port, seed_older } => match unsafe { dev::serve::the_users_marker_consumed() }.and_then(|()| dev::serve::start(&data, port, seed_older.as_deref())) {
            Ok(mut served) => {
                if !data.join("measure").is_dir() && tracing::enabled!(tracing::Level::DEBUG) {
                    let parts = served.node.parts();
                    assert!(parts.output.at_commit.set(Box::new(|committed, agent, seq| {
                        if committed { tracing::debug!("output committed {agent} {seq}"); }
                    })).is_ok());
                    assert!(served.node.output_notice.set(Box::new(|| tracing::debug!("output published"))).is_ok());
                    workriver::inputs::watch(parts.b, Box::new(|| tracing::debug!("inputs handled")));
                }
                println!("serving {} on {}", data.display(), served.node.addr());
                match served.node.run() {
                    Ok(()) => 0,
                    Err(e) => {
                        eprintln!("the daemon ended: {e}");
                        1
                    }
                }
            }
            Err(e) => {
                eprintln!("{e:#}");
                1
            }
        },
        Cmd::Open { data, print, port } => match dev::user::open(&data, port) {
            Ok(opened) if print => {
                println!("{}", opened.address);
                0
            }
            // The browser opens a page of the private directory that sends it on to the
            // address: the code is never an argument of a process (rule 2).
            Ok(opened) => {
                let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
                let page = match dev::user::opener_page(&data, &opened.address, &opened.code) {
                    Ok(p) => p,
                    Err(e) => {
                        eprintln!("{e:#}");
                        std::process::exit(1);
                    }
                };
                match std::process::Command::new(opener).arg(&page).status() {
                    Ok(s) if s.success() => 0,
                    _ => {
                        eprintln!("the browser could not be opened; run again with --print and open the address yourself");
                        1
                    }
                }
            }
            Err(e) => {
                eprintln!("{e:#}");
                1
            }
        },
        Cmd::Status { data } => match dev::user::status(&data) {
            Ok(s) => {
                println!("{s}");
                0
            }
            Err(e) => {
                eprintln!("{e:#}");
                1
            }
        },
        Cmd::Seed { data, profile, seed, harness } => {
            let Some(p) = dev::seed::profile::named(&profile) else {
                eprintln!("no profile {profile}: empty, small, year or demo");
                std::process::exit(2);
            };
            match std::env::current_exe().map_err(anyhow::Error::from).and_then(|exe| dev::seed::harnesses(&harness, &exe)).and_then(|local| dev::seed::run(&data, p, seed, &local)) {
                Ok(r) => {
                    let rows: serde_json::Map<String, serde_json::Value> = r.rows.iter().map(|(k, v)| (k.clone(), (*v).into())).collect();
                    let out = serde_json::json!({"profile": r.profile, "seed": r.seed, "seconds": r.seconds, "bytes": r.bytes, "output_files": r.output_files, "output_rows": r.output_rows, "rows": rows,
                        "spent": {"output_files": r.spent.output.as_secs_f64()}});
                    println!("{out}");
                    0
                }
                Err(e) => {
                    eprintln!("{e:#}");
                    1
                }
            }
        }
    };
    std::process::exit(code);
}

#[tokio::test]
async fn a_start_at_trace_logs_neither_token() {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::{WebSocketStream, tungstenite::{Message, protocol::Role}};
    use tracing_subscriber::{Layer, layer::SubscriberExt, util::SubscriberInitExt};
    use workriver::{access, agents, ids::{Fresh, AgentId, ProjectId}};

    static LOG: std::sync::Mutex<Vec<u8>> = std::sync::Mutex::new(Vec::new());
    let layer = tracing_subscriber::fmt::layer().with_writer(|| tracing_subscriber::fmt::MakeWriter::make_writer(&LOG))
        .with_filter(tracing_subscriber::EnvFilter::new("trace"))
        .with_filter(tracing_subscriber::filter::filter_fn(|m| show(m.target())));
    tracing_subscriber::registry().with(layer).try_init().unwrap();
    tracing::trace!("log enabled");
    let start = agents::MachineOrder::Start(agents::Launch {
        agent: AgentId::new(), generation: 1, role: access::Role::Worker, project: ProjectId::new(), intent: None,
        name: "worker".into(), harness: "test".into(), harness_path: None, model: None, dir: ".".into(), resume: None,
        agent_token: access::Secret::sample(), sidecar_token: access::Secret::sample(),
    });
    let (a, b) = tokio::net::UnixStream::pair().unwrap();
    let mut a = WebSocketStream::from_raw_socket(a, Role::Server, None).await;
    let mut b = WebSocketStream::from_raw_socket(b, Role::Client, None).await;
    a.send(Message::text(serde_json::to_string(&start).unwrap())).await.unwrap();
    let frame = b.next().await.unwrap().unwrap().into_text().unwrap();
    let agents::MachineOrder::Start(l) = start else { unreachable!() };
    let text = String::from_utf8_lossy(&LOG.lock().unwrap()).into_owned();
    assert!(text.contains("log enabled"));
    for token in [l.agent_token, l.sidecar_token] {
        assert!(frame.contains(token.expose()));
        assert!(!text.contains(token.expose()), "a token reached the log");
    }
}
