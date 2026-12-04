//! `workriver-next`, the development build's executable (docs/design/next/page.md 21.3, A0),
//! built only with the feature `dev`; the product's `main.rs` is untouched.
//!
//! - `serve --data <dir> --port <n>`: the next model's daemon on `<dir>`, its agents on the
//!   fake harness, until it is stopped. Creating `<dir>/end` ends its sidecars and harnesses.
//! - `seed --data <dir> --profile small|year|demo --seed <n>`: a new data directory with that
//!   profile of made-up records; prints what it wrote, with its time and size, as JSON.
//! - `host <dir>` and `--fake-harness`: the roles its sidecars and their harness play.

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
    /// Run the daemon on a data directory, its agents on the fake harness.
    Serve {
        #[arg(long)]
        data: PathBuf,
        #[arg(long)]
        port: u16,
    },
    /// Write a profile of made-up records into a new data directory.
    Seed {
        #[arg(long)]
        data: PathBuf,
        #[arg(long)]
        profile: String,
        #[arg(long, default_value_t = 1)]
        seed: u64,
    },
    /// A sidecar with the fake adapter (started by the daemon).
    #[command(hide = true)]
    Host { dir: PathBuf },
}

fn main() {
    let _ = tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::from_default_env()).with_writer(std::io::stderr).try_init();
    if std::env::args().nth(1).as_deref() == Some("--fake-harness") {
        std::process::exit(dev::fake_harness());
    }
    let code = match Cli::parse().cmd {
        Cmd::Host { dir } => dev::host(&dir),
        Cmd::Serve { data, port } => match dev::serve::start(&data, port) {
            Ok(mut served) => {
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
        Cmd::Seed { data, profile, seed } => {
            let Some(p) = dev::seed::profile::named(&profile) else {
                eprintln!("no profile {profile}: small, year or demo");
                std::process::exit(2);
            };
            match dev::seed::run(&data, p, seed) {
                Ok(r) => {
                    let rows: serde_json::Map<String, serde_json::Value> = r.rows.iter().map(|(k, v)| (k.clone(), (*v).into())).collect();
                    let out = serde_json::json!({"profile": r.profile, "seed": r.seed, "seconds": r.seconds, "bytes": r.bytes, "output_files": r.output_files, "output_rows": r.output_rows, "rows": rows,
                        "spent": {"forward_and_apply": r.spent.forward.as_secs_f64(), "order_arrived": r.spent.order.as_secs_f64(), "arrive_messages": r.spent.arrive.as_secs_f64(), "output_files": r.spent.output.as_secs_f64()}});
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
