//! Claude plan usage, read with Claude Code's own sign-in: the login keychain
//! on a Mac, else `.credentials.json` in its config directory.

use crate::{
    Error, Result,
    usage::{
        model::{Account, Kind, Provider, Report, SESSION, Section, WEEK, Window, title_case},
        probe::{HostPath, Probe, Request, Secret},
        service::{Meta, Service, Timestamp, json},
    },
};
use serde::Deserialize;
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) const URL: &str = "https://api.anthropic.com/api/oauth/usage";
pub(crate) const PROFILE: &str = "https://api.anthropic.com/api/oauth/profile";
pub(crate) const BETA: &str = "oauth-2025-04-20";
/// The usage endpoint serves Claude Code's OAuth clients.
pub(crate) const AGENT: &str = "claude-code/2.1.0";
pub(crate) const KEYCHAIN: &str = "Claude Code-credentials";

pub(crate) struct Claude;

/// What the sign-in says about itself, which the usage response does not.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SignIn {
    pub plan: Option<String>,
    pub tier: Option<String>,
    pub email: Option<String>,
}

static META: Meta = Meta::new("claude", "Claude")
    .icon("icons/agent-claude.svg")
    .dashboard("https://claude.ai/settings/usage")
    .status_page("https://status.anthropic.com");

impl Service for Claude {
    fn meta(&self) -> &'static Meta {
        &META
    }

    fn fetch(&self, probe: &mut Probe) -> Option<Result<Report>> {
        let credentials = match sign_in(probe)? {
            Ok(credentials) => credentials,
            Err(error) => return Some(Err(error)),
        };
        let token = probe.field(&credentials, &["claudeAiOauth", "accessToken"])?;
        let body = match probe.body(request(URL, &token)) {
            Ok(body) => body,
            Err(error) => return Some(Err(error)),
        };
        // `.claude.json` names whichever account last signed in on the host,
        // not necessarily the one this token belongs to.
        let email = probe
            .body(request(PROFILE, &token))
            .ok()
            .and_then(|profile| profile_email(&profile));
        let sign_in = SignIn {
            plan: probe.text(&credentials, &["claudeAiOauth", "subscriptionType"]),
            tier: probe.text(&credentials, &["claudeAiOauth", "rateLimitTier"]),
            email,
        };
        Some(parse(&body, sign_in))
    }
}

/// Picks the stored sign-in of the account `.claude.json` names. Agents started
/// outside the desktop session use `.credentials.json`, so the keychain can
/// hold an older account, and the file can too. Neither matching is an error.
pub(crate) fn sign_in(probe: &mut Probe) -> Option<Result<Secret>> {
    let active = [
        HostPath::env_or("CLAUDE_CONFIG_DIR", "", ".claude.json"),
        HostPath::home(".claude.json"),
    ]
    .iter()
    .find_map(|path| probe.file_text(path, &["oauthAccount", "accountUuid"]));
    let Some(active) = active else {
        return keychain(probe)
            .or_else(|| probe.file(&credentials_file()))
            .map(Ok);
    };
    let mut found = false;
    let mut expired = None;
    for source in [Source::Keychain, Source::File, Source::Desktop] {
        let credentials = match source {
            Source::Keychain => keychain(probe),
            Source::File => probe.file(&credentials_file()),
            Source::Desktop => desktop_keychain(probe),
        };
        let Some(credentials) = credentials else {
            continue;
        };
        found = true;
        let owner = probe.text(&credentials, &["claudeAiOauth", "accountUuid"]);
        if owner.is_some_and(|owner| owner != active) {
            continue;
        }
        // Claude Code refreshes only the copy it uses, so another copy of the
        // same account can hold an expired token.
        if has_expired(probe, &credentials) {
            expired.get_or_insert(credentials);
            continue;
        }
        return Some(Ok(credentials));
    }
    if let Some(credentials) = expired {
        return Some(Ok(credentials));
    }
    found.then_some(Err(Error::UsageKeychainLocked))
}

fn has_expired(probe: &mut Probe, credentials: &Secret) -> bool {
    let Some(expires) = probe
        .text(credentials, &["claudeAiOauth", "expiresAt"])
        .and_then(|millis| millis.parse::<f64>().ok())
    else {
        return false;
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    expires / 1000. <= now.as_secs_f64()
}

enum Source {
    Keychain,
    File,
    /// Last, since it starts a job on the host.
    Desktop,
}

fn credentials_file() -> HostPath {
    HostPath::env_or("CLAUDE_CONFIG_DIR", ".claude", ".credentials.json")
}

fn request(url: &str, token: &Secret) -> Request {
    Request::get(url)
        .bearer(token)
        .header("anthropic-beta", BETA)
        .header("User-Agent", AGENT)
}

pub(crate) fn profile_email(body: &str) -> Option<String> {
    let profile: Profile = json(body).ok()?;
    profile
        .account?
        .email
        .filter(|email| !email.trim().is_empty())
}

/// Claude Code keeps its sign-in under the user's account name. Asked by
/// service alone, `security` may answer with another account's item first,
/// such as one `sudo claude` left under `root` holding only MCP sign-ins, so
/// the user's own item is asked for before any item of the service.
pub(crate) fn keychain(probe: &mut Probe) -> Option<Secret> {
    if !probe.is_macos() {
        return None;
    }
    let user = probe.env_text("USER");
    [user.as_deref(), None].into_iter().find_map(|account| {
        let credentials = probe.keychain(KEYCHAIN, account)?;
        signed_in(probe, credentials)
    })
}

/// Over SSH a Mac's login keychain is locked, so this reads it in the
/// session logged in at its screen.
fn desktop_keychain(probe: &mut Probe) -> Option<Secret> {
    if !probe.is_macos() {
        return None;
    }
    let user = probe.env_text("USER")?;
    let credentials = probe.desktop_keychain(KEYCHAIN, &user)?;
    signed_in(probe, credentials)
}

fn signed_in(probe: &mut Probe, credentials: Secret) -> Option<Secret> {
    probe.field(&credentials, &["claudeAiOauth", "accessToken"])?;
    Some(credentials)
}

pub(crate) fn parse(body: &str, sign_in: SignIn) -> Result<Report> {
    let usage: Usage = json(body)?;
    let mut windows: Vec<Window> = usage
        .limits
        .unwrap_or_default()
        .into_iter()
        .filter_map(|limit| {
            let kind = match limit.kind.as_str() {
                "session" => Kind::Session,
                "weekly_all" => Kind::Weekly,
                "weekly_scoped" => Kind::Named(
                    limit
                        .scope?
                        .model?
                        .display_name
                        .filter(|name| !name.trim().is_empty())?,
                ),
                _ => return None,
            };
            let length = if kind == Kind::Session { SESSION } else { WEEK };
            Some(Window::new(
                kind,
                limit.percent?,
                limit.resets_at.as_ref().and_then(Timestamp::time),
                Some(length),
            ))
        })
        .collect();
    if windows.is_empty() {
        windows = [
            (Kind::Session, usage.five_hour, SESSION),
            (Kind::Weekly, usage.seven_day, WEEK),
        ]
        .into_iter()
        .filter_map(|(kind, window, length)| {
            let window = window?;
            Some(Window::new(
                kind,
                window.utilization?,
                window.resets_at.as_ref().and_then(Timestamp::time),
                Some(length),
            ))
        })
        .collect();
    }
    let account = Account {
        email: sign_in.email,
        plan: plan(sign_in.plan.as_deref(), sign_in.tier.as_deref()),
    };
    let shares: Vec<_> = usage
        .seven_day_breakdown
        .map(|breakdown| breakdown.rows)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|row| Some((row.display_name?, row.percent.filter(|p| *p > 0.)? as f32)))
        .collect();
    let spend = usage.spend.map(|spend| Section::Facts {
        title: "Extra usage".into(),
        facts: if spend.enabled.unwrap_or(false) {
            let used = spend.used.as_ref().and_then(Money::text);
            let limit = spend.limit.as_ref().and_then(Money::text);
            vec![(
                "This month".into(),
                match (used, limit) {
                    (Some(used), Some(limit)) => format!("{used} of {limit}"),
                    (Some(used), None) => used,
                    _ => "On".into(),
                },
            )]
        } else {
            vec![("Status".into(), "Off".into())]
        },
    });
    Ok(
        Report::new(Provider(&Claude), account, windows).with_sections(
            (!shares.is_empty())
                .then(|| Section::Shares {
                    title: "This week by surface".into(),
                    shares,
                })
                .into_iter()
                .chain(spend),
        ),
    )
}

/// `max` on tier `default_claude_max_20x` is `Max 20x`.
pub(crate) fn plan(subscription: Option<&str>, tier: Option<&str>) -> Option<String> {
    let name = title_case(subscription?);
    let multiple = tier
        .and_then(|tier| tier.rsplit('_').next())
        .filter(|last| {
            last.strip_suffix('x')
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        });
    (!name.is_empty()).then(|| match multiple {
        Some(multiple) => format!("{name} {multiple}"),
        None => name,
    })
}

#[derive(Deserialize)]
struct Profile {
    account: Option<ProfileAccount>,
}

#[derive(Deserialize)]
struct ProfileAccount {
    email: Option<String>,
}

#[derive(Deserialize)]
struct Usage {
    limits: Option<Vec<Limit>>,
    five_hour: Option<FixedWindow>,
    seven_day: Option<FixedWindow>,
    seven_day_breakdown: Option<Breakdown>,
    spend: Option<Spend>,
}

#[derive(Deserialize)]
struct Limit {
    kind: String,
    percent: Option<f64>,
    resets_at: Option<Timestamp>,
    scope: Option<Scope>,
}

#[derive(Deserialize)]
struct Scope {
    model: Option<Model>,
}

#[derive(Deserialize)]
struct Model {
    display_name: Option<String>,
}

#[derive(Deserialize)]
struct FixedWindow {
    utilization: Option<f64>,
    resets_at: Option<Timestamp>,
}

#[derive(Deserialize)]
struct Breakdown {
    rows: Vec<BreakdownRow>,
}

#[derive(Deserialize)]
struct BreakdownRow {
    display_name: Option<String>,
    percent: Option<f64>,
}

#[derive(Deserialize)]
struct Spend {
    enabled: Option<bool>,
    used: Option<Money>,
    limit: Option<Money>,
}

#[derive(Deserialize)]
struct Money {
    amount_minor: i64,
    currency: String,
    exponent: u32,
}

impl Money {
    /// `12.34 EUR`, in the currency's own minor units.
    fn text(&self) -> Option<String> {
        let scale = 10_i64.checked_pow(self.exponent.min(6))?;
        let sign = if self.amount_minor < 0 { "-" } else { "" };
        let amount = self.amount_minor.unsigned_abs();
        let scale = scale.unsigned_abs();
        let currency = self.currency.trim();
        Some(if self.exponent == 0 {
            format!("{sign}{amount} {currency}")
        } else {
            format!(
                "{sign}{}.{:0width$} {currency}",
                amount / scale,
                amount % scale,
                width = self.exponent.min(6) as usize
            )
        })
    }
}
