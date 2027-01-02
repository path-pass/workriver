//! The two services, the sidecar and the agent command line.
use std::path::PathBuf;

use clap::{Parser, Subcommand};
use workriver::{check_data, machine::Machine, node, settings};
use workriver_sidecar::{adapter, host};

#[derive(Parser)]
#[command(version, disable_help_subcommand = true)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(flatten)]
    Agent(workriver::cli::Command),
    /// Set the page account's password on the always-on machine.
    #[command(subcommand)]
    Account(workriver::cli::Account),
    /// Create the private data directory and settings before starting either service.
    Init {
        #[arg(long, value_name = "DIR")]
        data: PathBuf,
        #[arg(long, required_unless_present = "join")]
        name: Option<String>,
        #[arg(long, default_value_t = settings::PAGE_PORT)]
        page_port: u16,
        /// To join another machine's workriver: the name you give ssh for that machine.
        #[arg(long, value_name = "NAME", requires = "join", conflicts_with_all = ["name", "page_port"])]
        ssh: Option<String>,
        /// To join: the JSON object that workriver's page gives for this machine.
        #[arg(long, value_name = "JSON", requires = "ssh")]
        join: Option<String>,
    },
    /// Run the data and page service.
    Serve {
        #[arg(long)]
        data: PathBuf,
    },
    /// Run the machine service on this computer.
    Machine {
        #[arg(long)]
        data: PathBuf,
    },
    /// Whether this version would change the format of the data (exit status 3) or not (0). With
    /// --stopped: whether nothing runs on them (0). Anything else is neither.
    #[command(hide = true)]
    CheckData {
        #[arg(long)]
        data: PathBuf,
        #[arg(long)]
        stopped: bool,
    },
    #[command(hide = true)]
    Host {
        #[arg(long)]
        lock_fd: std::os::fd::RawFd,
        dir: PathBuf,
    },
}

fn main() {
    let command = workriver::cli::parse::<Cli>().command;
    if matches!(command, Command::Serve { .. } | Command::Machine { .. }) {
        // SAFETY: neither service has started another thread.
        unsafe { node::clear_environment() };
        tracing_subscriber::fmt().with_writer(std::io::stderr).with_max_level(tracing::Level::WARN).init();
    }
    if let Err(e) = run(command) {
        eprintln!("{e:#}");
        std::process::exit(1);
    }
}

fn run(command: Command) -> anyhow::Result<()> {
    match command {
        Command::Init { data, name, page_port, ssh, join } => {
            let given = std::path::absolute(data)?;
            let (file, new, role) = match (ssh, join) {
                (Some(ssh), Some(join)) => settings::join(&given, &ssh, &join).map(|(file, new)| (file, new, "machine"))?,
                _ => (settings::init(&given, &name.unwrap_or_default(), page_port)?, true, "serve"),
            };
            let before = if new { "" } else { "already joined: " };
            println!("{before}{}\nnext: {}", file.display(), settings::command(role, &given));
            Ok(())
        }
        Command::Account(account) => account.run(),
        Command::Agent(command) => {
            if let Err((code, message)) = command.run() {
                eprintln!("{message}");
                std::process::exit(code.into());
            }
            Ok(())
        }
        Command::Serve { data } => {
            let given = std::path::absolute(data)?;
            let data = node::data_dir(&given)?;
            let mut service = node::Node::data(&data, &given, node::serve_lock(&data)?, None)?.start()?;
            println!("serving on {}", service.addr());
            service.run().map_err(anyhow::Error::msg)
        }
        Command::Machine { data } => {
            let data = node::data_dir(&std::path::absolute(data)?)?;
            Machine::open(&data, 0)?.run()
        }
        Command::CheckData { data, stopped } => {
            let given = std::path::absolute(data)?;
            let (status, said) = if stopped { check_data::stopped(&given)? } else { check_data::format(&given)? };
            println!("{said}");
            std::process::exit(status)
        }
        Command::Host { dir, lock_fd } => {
            std::process::exit(host::run(&dir, Some(lock_fd), &|l, e| adapter::make(&l.harness, l, e)));
        }
    }
}
