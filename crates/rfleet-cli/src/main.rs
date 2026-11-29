mod cli;

use std::io::Write;
use std::process::ExitCode;

use clap::{CommandFactory, Parser};
use cli::{Cli, Command, CompletionCmd};

fn main() -> ExitCode {
    let cli = Cli::parse();
    if cli.verbose {
        env_logger::Builder::new()
            .filter_module("rfleet::git", log::LevelFilter::Debug)
            .format(|buf, record| writeln!(buf, "+ {}", record.args()))
            .init();
    }
    match run(cli.command) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("rfleet: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(command: Command) -> anyhow::Result<ExitCode> {
    match command {
        Command::Completion(CompletionCmd::Zsh) => {
            let mut cmd = Cli::command();
            clap_complete::generate(
                clap_complete::Shell::Zsh,
                &mut cmd,
                "rfleet",
                &mut std::io::stdout(),
            );
            Ok(ExitCode::SUCCESS)
        }
        Command::Mirror(_) | Command::Template(_) | Command::Workspace(_) => {
            anyhow::bail!("not implemented yet")
        }
    }
}
