//! The one local command (permissions.md A1), separate from agent commands.
use std::io::IsTerminal;
use std::path::PathBuf;

#[derive(clap::Subcommand)]
pub enum Account {
    /// Create the account or replace its password, ending all page sessions.
    Password {
        name: String,
        #[arg(long)]
        data: PathBuf,
    },
}

impl Account {
    pub fn run(self) -> anyhow::Result<()> {
        let Self::Password { name, data } = self;
        crate::access::password::check_name(&name)?;
        anyhow::ensure!(std::io::stdin().is_terminal(), "enter the password on a terminal");
        let socket = data.join("api.sock");
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        // SAFETY: geteuid takes no arguments and cannot fail.
        drop(runtime.block_on(crate::link::client::password_socket(&socket, unsafe { libc::geteuid() }))?);
        let password = rpassword::prompt_password("Password: ")?;
        let again = rpassword::prompt_password("Repeat password: ")?;
        anyhow::ensure!(password == again, "the passwords do not match");
        let result = runtime.block_on(crate::link::client::password(&socket, &name, &password))?;
        if result.created {
            println!("Account «{name}» created.");
        } else {
            println!("Password of «{name}» replaced; {} page sessions ended.", result.ended);
        }
        Ok(())
    }
}

/// A parser error normally repeats an unexpected argument. It might be a
/// password someone tried to supply on the command line.
pub fn parse<T: clap::Parser>() -> T {
    T::try_parse().unwrap_or_else(|error| {
        if error.use_stderr() && std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("account")) {
            eprintln!("usage: account password NAME --data DIR");
            std::process::exit(2);
        }
        error.exit()
    })
}
