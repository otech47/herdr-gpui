//! A remote host's limits as Jarvis last read them, for a host SSH cannot
//! reach. Jarvis reads each host's sign-ins on that host and serves only the
//! numbers.

use super::{
    model::{Account, Kind, Report, Window},
    registry,
};
use serde::Deserialize;
use std::time::{Duration, SystemTime};
use url::Url;

#[derive(Deserialize)]
struct Limits {
    accounts: Vec<Signed>,
}

/// One account and the hosts signed in to it.
#[derive(Deserialize)]
struct Signed {
    provider: String,
    email: Option<String>,
    plan: Option<String>,
    windows: Vec<Limit>,
    #[serde(default)]
    stale: bool,
    hosts: Vec<Device>,
}

#[derive(Deserialize)]
struct Limit {
    kind: String,
    label: String,
    used: f64,
    resets_at: Option<f64>,
}

#[derive(Deserialize)]
struct Device {
    id: String,
}

impl From<Limit> for Window {
    fn from(limit: Limit) -> Self {
        let (kind, length) = match limit.kind.as_str() {
            "session" => (Kind::Session, None),
            "week" => (Kind::Weekly, None),
            _ => (Kind::Named(limit.label), Some(super::model::WEEK)),
        };
        let resets = limit
            .resets_at
            .and_then(|at| Duration::try_from_secs_f64(at).ok())
            .and_then(|at| SystemTime::UNIX_EPOCH.checked_add(at));
        Self::new(kind, limit.used, resets, length)
    }
}

/// The reports of the accounts signed in on `host`, the name SSH and Jarvis
/// both have for it. Numbers Jarvis could not refresh are left out.
pub(super) fn reports(urls: &[Url], host: &str) -> crate::Result<Vec<Report>> {
    let limits: Limits = crate::jarvis::get(urls.to_vec(), "/v1/limits")?;
    Ok(limits
        .accounts
        .into_iter()
        .filter(|account| !account.stale && account.hosts.iter().any(|device| device.id == host))
        .filter_map(|account| {
            let windows = account.windows.into_iter().map(Window::from).collect();
            let signed = Account {
                email: account.email,
                plan: account.plan,
            };
            Some(Report::new(
                registry::find(&account.provider)?,
                signed,
                windows,
            ))
        })
        .collect())
}
