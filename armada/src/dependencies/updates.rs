use std::io::{self, Read, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::thread;
use std::time::Duration;

use serde_json::Value;

use super::catalog::Package;
use super::{check_cancel, invalid};
use crate::localization::tr_format;

const MAX_PACKAGE_BYTES: u64 = 4_000_000_000;
const MAX_RELEASE_BYTES: u64 = 8 << 20;
const METADATA_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Version(Vec<u64>);

impl Version {
    pub(super) fn parse(text: &str) -> Option<Self> {
        Self::numeric(text.strip_prefix(['v', 'V']).unwrap_or(text))
    }

    fn numeric(text: &str) -> Option<Self> {
        let mut parts: Vec<u64> = text
            .split('.')
            .map(|part| {
                part.bytes()
                    .all(|byte| byte.is_ascii_digit())
                    .then(|| part.parse().ok())
                    .flatten()
            })
            .collect::<Option<_>>()?;
        while parts.last() == Some(&0) {
            parts.pop();
        }
        Some(Self(parts))
    }
}

#[derive(Clone, Debug)]
pub(super) struct Download {
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

impl From<&Package> for Download {
    fn from(package: &Package) -> Self {
        Self {
            url: package.url.to_owned(),
            size: package.size,
            sha256: package.sha256.to_owned(),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Release {
    pub version: String,
    pub(super) number: Version,
    pub(super) download: Download,
}

impl Release {
    pub(crate) fn is_newer(&self, installed: &Version) -> bool {
        self.number > *installed
    }

    pub(crate) fn notice(&self, package: &Package, installed: &str) -> String {
        tr_format(
            "A newer version is out: {name} {version} (you have {installed}).",
            &[
                ("name", &package.title),
                ("version", &self.version),
                ("installed", &installed),
            ],
        )
    }

    fn pinned(package: &Package, installed: &Version) -> Option<Self> {
        let release = Self {
            version: package.version.to_owned(),
            number: Version::parse(package.version)?,
            download: package.into(),
        };
        release.is_newer(installed).then_some(release)
    }
}

pub(super) fn pick_release(
    package: &Package,
    installed: &Version,
    releases: &Value,
) -> Option<Release> {
    releases
        .as_array()?
        .iter()
        .filter_map(|entry| parse_release(package, entry))
        .filter(|release| release.is_newer(installed))
        .max_by(|left, right| left.number.cmp(&right.number))
}

fn parse_release(package: &Package, entry: &Value) -> Option<Release> {
    let follow = package.follow.as_ref()?;
    if entry["draft"].as_bool()? || entry["prerelease"].as_bool()? {
        return None;
    }
    let tag = entry["tag_name"].as_str()?;
    let version = tag.strip_prefix(follow.tag_prefix)?;
    let number = Version::numeric(version)?;
    let name = format!("{}{}{}", follow.asset_prefix, version, follow.asset_suffix);
    let mut matches = entry["assets"]
        .as_array()?
        .iter()
        .filter(|asset| asset["name"].as_str() == Some(&name));
    let asset = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    let size = asset["size"].as_u64()?;
    let digest = asset["digest"].as_str()?.strip_prefix("sha256:")?;
    if size == 0
        || size > (package.size.saturating_mul(4)).min(MAX_PACKAGE_BYTES)
        || digest.len() != 64
        || !digest.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return None;
    }
    Some(Release {
        version: version.to_owned(),
        number,
        download: Download {
            url: format!(
                "https://github.com/{}/releases/download/{tag}/{name}",
                follow.repo
            ),
            size,
            sha256: digest.to_ascii_lowercase(),
        },
    })
}

pub(crate) fn check_releases(
    installed: Vec<(&'static Package, Version)>,
    cancel: &AtomicBool,
) -> Vec<(&'static Package, Release)> {
    let mut feeds = std::collections::BTreeMap::new();
    for (package, _) in &installed {
        if let Some(follow) = &package.follow {
            feeds.entry(follow.repo).or_insert(None);
        }
    }
    thread::scope(|scope| {
        for (repo, feed) in &mut feeds {
            scope.spawn(move || {
                let url = format!("https://api.github.com/repos/{repo}/releases?per_page=100");
                let mut bytes = Vec::new();
                if transfer(
                    &url,
                    &mut bytes,
                    MAX_RELEASE_BYTES,
                    Some(METADATA_TIMEOUT),
                    cancel,
                )
                .is_ok()
                {
                    *feed = serde_json::from_slice::<Value>(&bytes).ok();
                }
            });
        }
    });
    installed
        .into_iter()
        .filter_map(|(package, version)| {
            let update = match &package.follow {
                Some(follow) => pick_release(package, &version, feeds[follow.repo].as_ref()?)?,
                None => Release::pinned(package, &version)?,
            };
            Some((package, update))
        })
        .collect()
}

pub(crate) fn transfer(
    url: &str,
    output: &mut (impl Write + Send),
    limit: u64,
    timeout: Option<Duration>,
    cancel: &AtomicBool,
) -> io::Result<()> {
    check_cancel(cancel)?;
    let mut command = Command::new("curl");
    command
        .args([
            "-q",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "5",
            "--connect-timeout",
            "12",
            "--speed-time",
            "12",
            "--speed-limit",
            "1",
            "--user-agent",
            env!("CARGO_PKG_NAME"),
            "--max-filesize",
        ])
        .arg(limit.to_string());
    if let Some(timeout) = timeout {
        command.args(["--max-time", &timeout.as_secs_f64().max(0.001).to_string()]);
    }
    let mut curl = command.arg(url).stdout(Stdio::piped()).spawn()?;
    let stdout = curl.stdout.take().expect("curl has piped output");
    let (result, bytes) = thread::scope(|scope| {
        let writer = scope.spawn(move || io::copy(&mut stdout.take(limit + 1), output));
        let result = loop {
            if let Err(error) = check_cancel(cancel) {
                break Err(error);
            }
            match curl.try_wait() {
                Ok(Some(status)) if status.success() => break Ok(()),
                Ok(Some(status)) => {
                    break Err(io::Error::other(format!("Download failed ({status})")));
                }
                Ok(None) => thread::sleep(Duration::from_millis(50)),
                Err(error) => break Err(error),
            }
        };
        if result.is_err() {
            let _ = curl.kill();
            let _ = curl.wait();
        }
        (result, writer.join().expect("curl output writer panicked"))
    });
    if bytes? > limit {
        return Err(invalid("Download exceeds its size limit."));
    }
    result
}
