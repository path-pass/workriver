//! The two services, the sidecar and the agent command line.
use std::path::PathBuf;

use clap::{Parser, Subcommand};
use workriver::{machine::Machine, node};
use workriver_sidecar::{adapter, host};

#[derive(Parser)]
#[command(disable_help_subcommand = true)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show your commands kept on this machine.
    Kept {
        #[arg(value_parser = clap::value_parser!(i64).range(1..))]
        n: Option<i64>,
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
    let command = Cli::parse().command;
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
        Command::Kept { n } => {
            if let Err((code, message)) = workriver::cli::kept(n) {
                eprintln!("{message}");
                std::process::exit(code.into());
            }
            Ok(())
        }
        Command::Serve { data } => {
            let data = std::path::absolute(data)?;
            let mut service = node::Node::data(&data, node::serve_lock(&data)?, None, None)?.start()?;
            println!("serving on {}", service.addr());
            service.run().map_err(anyhow::Error::msg)
        }
        Command::Machine { data } => Machine::open(&std::path::absolute(data)?, 0)?.run(),
        Command::Host { dir, lock_fd } => {
            std::process::exit(host::run(&dir, Some(lock_fd), &|l, e| adapter::make(&l.harness, l, e)));
        }
    }
}
