//! Serves the session board of one or more Herdr daemons as JSON on a
//! loopback port. The contract is in the `herdr-board` crate's README.

mod args;
mod devices;
mod error;
mod feed;
mod http;
mod hub;
mod monitoring;
#[cfg(test)]
mod tests;

pub use error::{Error, Result};

use args::Command;
use std::{io::Write, process::ExitCode, sync::Arc};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("herdr-board-server: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let args = match Command::parse(std::env::args().skip(1))? {
        Command::Serve(args) => args,
        Command::Sample => return print_sample(std::io::stdout()),
    };
    let named = devices::named(&args);
    let hub = Arc::new(hub::Hub::new()?);
    let listener = http::listen(args.port)?;
    if let Ok(address) = listener.local_addr() {
        eprintln!("herdr-board-server: serving http://{address}/board");
    }
    feed::follow(&hub, named.clone());
    devices::watch(hub.clone(), named);
    http::serve(&listener, &hub);
    Ok(())
}

fn print_sample(mut to: impl Write) -> Result<()> {
    let board = herdr_board::sample().board.to_json()?;
    writeln!(to, "{board}").map_err(Error::Print)
}
