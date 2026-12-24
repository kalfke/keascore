use std::{net::SocketAddr, path::PathBuf, time::Duration};

use anyhow::{Context, Result, bail};

#[derive(Clone, Debug)]
pub struct Config {
    pub bind: SocketAddr,
    pub data_dir: PathBuf,
    /// Holds the Android app for download (keascore.apk and keascore.json), if there is one.
    pub apk_dir: PathBuf,
    /// False: serve what is stored, and send no request to a public source.
    pub fetch: bool,
    /// How often to read the scores while a followed event is live.
    pub live_interval: Duration,
    /// The key of TheSportsDB. The free key is public.
    pub sportsdb_key: String,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Reads the settings through `get` (the environment, or a map in tests).
    /// Empty values count as unset.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let var = |name: &str| {
            get(name)
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        };
        let data_dir = PathBuf::from(var("KEASCORE_DATA_DIR").unwrap_or_else(|| "./data".into()));
        let bind = var("KEASCORE_BIND").unwrap_or_else(|| "0.0.0.0:8080".into());
        let live = var("KEASCORE_LIVE_SECS").unwrap_or_else(|| "60".into());
        let live: u64 = live
            .parse()
            .with_context(|| format!("KEASCORE_LIVE_SECS: expected a whole number, got {live:?}"))?;
        // Less than 30 s is not polite to the sources.
        if !(30..=3600).contains(&live) {
            bail!("KEASCORE_LIVE_SECS: expected 30..=3600, got {live}");
        }
        let fetch = match var("KEASCORE_FETCH").as_deref() {
            None | Some("true" | "1" | "yes" | "on") => true,
            Some("false" | "0" | "no" | "off") => false,
            Some(other) => bail!("KEASCORE_FETCH: expected a boolean, got {other:?}"),
        };
        Ok(Self {
            bind: bind.parse().with_context(|| {
                format!("KEASCORE_BIND: expected an address like 0.0.0.0:8080, got {bind:?}")
            })?,
            apk_dir: var("KEASCORE_APK_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| data_dir.join("apk")),
            fetch,
            live_interval: Duration::from_secs(live),
            sportsdb_key: var("KEASCORE_SPORTSDB_KEY").unwrap_or_else(|| "123".into()),
            data_dir,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_interval_has_a_polite_minimum() {
        let cfg = |v: &str| {
            let v = v.to_owned();
            Config::from_lookup(move |n| (n == "KEASCORE_LIVE_SECS").then(|| v.clone()))
        };
        assert!(cfg("5").is_err());
        assert!(cfg("x").is_err());
        assert_eq!(cfg("").unwrap().live_interval.as_secs(), 60);
        assert_eq!(cfg("90").unwrap().live_interval.as_secs(), 90);
    }
}
