//! A remote host's limits as Jarvis last read them, for a host SSH cannot
//! reach. Jarvis reads each host's sign-ins on that host and serves only the
//! numbers.

use super::{
    model::{Account, Report, Window},
    registry,
};
use serde::Deserialize;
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
    windows: Vec<Window>,
    #[serde(default)]
    stale: bool,
    hosts: Vec<Device>,
}

#[derive(Deserialize)]
struct Device {
    id: String,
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
            let signed = Account {
                email: account.email,
                plan: account.plan,
            };
            Some(Report::new(
                registry::find(&account.provider)?,
                signed,
                account.windows,
            ))
        })
        .collect())
}
