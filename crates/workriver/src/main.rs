//! The two services, the sidecar and the agent command line.
use std::path::PathBuf;

use clap::{Parser, Subcommand};
use workriver::{machine::Machine, node, settings};
use workriver_sidecar::{adapter, host};

#[derive(Parser)]
#[command(disable_help_subcommand = true)]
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
        #[arg(long)]
        name: String,
        #[arg(long, default_value_t = settings::PAGE_PORT)]
        page_port: u16,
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
        Command::Init { data, name, page_port } => {
            let given = std::path::absolute(data)?;
            let file = settings::init(&given, &name, page_port)?;
            let dir = given.display().to_string().replace('\\', "\\\\").replace('"', "\\\"")
                .replace('$', "\\$").replace('`', "\\`");
            println!("{}\nnext: workriver serve --data \"{dir}\"", file.display());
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
        Command::Host { dir, lock_fd } => {
            std::process::exit(host::run(&dir, Some(lock_fd), &|l, e| adapter::make(&l.harness, l, e)));
        }
    }
}
