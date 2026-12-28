//! Which of a host's daemons a pane belongs to, so two sessions on one
//! machine never claim each other's panes.
use crate::ConnectTarget;
use std::path::{Path, PathBuf};

/// One daemon, known by the socket path it gives its panes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaneOwner(Option<Identity>);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Identity {
    /// This machine's daemon, by the client socket the endpoint dials.
    Client(PathBuf),
    /// A remote daemon, by its session name; its paths are the remote's own.
    Session(String),
}

impl From<&ConnectTarget> for PaneOwner {
    fn from(target: &ConnectTarget) -> Self {
        Self(match target {
            ConnectTarget::Ssh { session, .. } => Some(Identity::Session(session.clone())),
            local => local.socket_path().ok().map(Identity::Client),
        })
    }
}

impl PaneOwner {
    /// Whether a pane whose `HERDR_SOCKET_PATH` was `socket` is this daemon's.
    /// A pane that did not say, from an older Herdr, is given the benefit of
    /// the doubt, as is a daemon whose socket cannot be named.
    pub fn owns(&self, socket: &str) -> bool {
        let (false, Some(identity)) = (socket.is_empty(), &self.0) else {
            return true;
        };
        let api = Path::new(socket);
        match identity {
            Identity::Client(client) => client_socket(api).as_deref() == Some(client.as_path()),
            Identity::Session(name) => session_name(api) == Some(name.as_str()),
        }
    }
}

/// The client socket a daemon serves beside its API socket, `herdr.sock`
/// beside `herdr-client.sock`, as [`ConnectTarget::socket_path`] derives it.
fn client_socket(api: &Path) -> Option<PathBuf> {
    let stem = api.file_stem()?.to_str()?;
    Some(api.parent()?.join(format!("{stem}-client.sock")))
}

/// `…/sessions/<name>/herdr.sock` belongs to session `name`; the socket in
/// the configuration root belongs to `default`.
fn session_name(api: &Path) -> Option<&str> {
    let directory = api.parent()?;
    if directory.parent()?.file_name()? == "sessions" {
        directory.file_name()?.to_str()
    } else {
        Some("default")
    }
}

#[cfg(test)]
mod tests;
