//! `[jarvis]`: where the sidebar's Jarvis section reads the user's requests.
use crate::{Error, Result};
use serde::Deserialize;
use url::Url;

const MAX_URLS: usize = 4;

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct JarvisSettings {
    urls: Vec<String>,
}

/// The addresses in the order they are tried. None leaves the section, and
/// its button, out of the app.
pub(super) fn urls(settings: JarvisSettings) -> Result<Vec<Url>> {
    if settings.urls.len() > MAX_URLS {
        return Err(Error::TooManyJarvisUrls(MAX_URLS));
    }
    settings
        .urls
        .into_iter()
        .map(|text| {
            Url::parse(text.trim())
                .ok()
                .filter(|url| matches!(url.scheme(), "http" | "https") && url.has_host())
                .ok_or(Error::JarvisUrl(text))
        })
        .collect()
}
