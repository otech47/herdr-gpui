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

pub use devices::{Endpoint, Route};
pub use error::{Error, Result};
pub use hub::{Followed, Hub, Link, Plan, Published};

use args::Command;
use std::{io::Write, sync::Arc};

/// Serves until the process ends, or prints the sample board.
pub fn run(args: impl IntoIterator<Item = String>) -> Result<()> {
    let args = match Command::parse(args)? {
        Command::Serve(args) => args,
        Command::Sample => return print_sample(std::io::stdout()),
    };
    let named = devices::named(&args);
    let hub = Arc::new(Hub::new()?);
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
