//! Help › Check for Updates: asks GitHub for the newest published release and compares it
//! with this build's version.
//!
//! The request runs `/usr/bin/curl` (part of every macOS install) on a background thread
//! instead of pulling an HTTP and TLS stack into the app for one request a month. The answer
//! is parsed here, with tests, so the dialog only has to show an [`UpdateCheck`].

use std::process::Command;

/// GitHub API address of the newest published release.
const LATEST_RELEASE_API: &str = "https://api.github.com/repos/acupofjose/portacap/releases/latest";
/// Page listing every release, for when there is nothing newer or nothing published yet.
pub const RELEASES_PAGE: &str = "https://github.com/acupofjose/portacap/releases";
/// Give up after this many seconds; the user is waiting on a dialog.
const TIMEOUT_SECONDS: &str = "10";

/// What the update check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheck {
    /// A newer release exists.
    Newer {
        /// Its version, without a leading "v".
        version: String,
        /// Its release page.
        page: String,
    },
    /// This build is the newest release (or newer, for a development build).
    UpToDate,
    /// The project has not published any release on GitHub yet.
    NoReleases,
    /// The check failed; the text says why, for the dialog.
    Failed(String),
}

/// Asks GitHub for the newest release. Blocks for up to ten seconds: call it on a
/// background thread.
pub fn check_for_updates(current_version: &str) -> UpdateCheck {
    let user_agent = format!("PortaCap/{current_version}");
    let output = Command::new("/usr/bin/curl")
        .args(["--silent", "--show-error", "--location", "--max-time", TIMEOUT_SECONDS])
        .args(["--header", "Accept: application/vnd.github+json"])
        .args(["--user-agent", &user_agent])
        .args(["--write-out", "\n%{http_code}"])
        .arg(LATEST_RELEASE_API)
        .output();
    let output = match output {
        Ok(output) => output,
        Err(error) => return UpdateCheck::Failed(format!("could not run curl: {error}")),
    };
    if !output.status.success() {
        let reason = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return UpdateCheck::Failed(if reason.is_empty() {
            "no connection".into()
        } else {
            reason
        });
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let (body, status) = text.rsplit_once('\n').unwrap_or(("", &text));
    interpret_response(status.trim(), body, current_version)
}

/// Turns GitHub's answer (HTTP status code and JSON body) into an [`UpdateCheck`].
pub fn interpret_response(status: &str, body: &str, current_version: &str) -> UpdateCheck {
    match status {
        "200" => {}
        // GitHub answers 404 for "latest release" when the repository has none.
        "404" => return UpdateCheck::NoReleases,
        "403" | "429" => {
            return UpdateCheck::Failed("GitHub is limiting requests; try later".into());
        }
        other => return UpdateCheck::Failed(format!("GitHub answered with status {other}")),
    }
    let Ok(release) = serde_json::from_str::<serde_json::Value>(body) else {
        return UpdateCheck::Failed("GitHub's answer could not be read".into());
    };
    let tag = release.get("tag_name").and_then(serde_json::Value::as_str).unwrap_or_default();
    let page = release.get("html_url").and_then(serde_json::Value::as_str).unwrap_or(RELEASES_PAGE);
    let (Some(latest), Some(current)) = (parse_version(tag), parse_version(current_version)) else {
        return UpdateCheck::Failed(format!("unexpected release name \"{tag}\""));
    };
    if latest > current {
        let version = tag.trim_start_matches(['v', 'V']).to_string();
        return UpdateCheck::Newer { version, page: page.to_string() };
    }
    UpdateCheck::UpToDate
}

/// Reads "1.2.3", "v1.2.3" or "1.2" (patch 0) as numbers that compare in release order.
/// Anything after a "-" or "+" (pre-release or build data) is ignored.
pub fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let core = text.trim().trim_start_matches(['v', 'V']);
    let core = core.split(['-', '+']).next()?;
    let mut parts = core.split('.').map(str::parse::<u64>);
    let major = parts.next()?.ok()?;
    let minor = parts.next().unwrap_or(Ok(0)).ok()?;
    let patch = parts.next().unwrap_or(Ok(0)).ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_parse_with_or_without_a_v() {
        assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("1.10"), Some((1, 10, 0)));
        assert_eq!(parse_version("2.0.0-beta.1"), Some((2, 0, 0)));
        assert_eq!(parse_version("latest"), None);
        assert_eq!(parse_version("1.2.3.4"), None);
    }

    #[test]
    fn a_newer_release_is_offered() {
        let body = r#"{"tag_name":"v1.2.0","html_url":"https://example.invalid/r/1.2.0"}"#;
        let check = interpret_response("200", body, "1.1.0");
        assert_eq!(
            check,
            UpdateCheck::Newer {
                version: "1.2.0".into(),
                page: "https://example.invalid/r/1.2.0".into()
            }
        );
    }

    #[test]
    fn versions_compare_as_numbers_not_text() {
        let body = r#"{"tag_name":"v1.10.0","html_url":"x"}"#;
        assert!(matches!(interpret_response("200", body, "1.9.0"), UpdateCheck::Newer { .. }));
    }

    #[test]
    fn the_same_or_an_older_release_is_up_to_date() {
        let body = r#"{"tag_name":"1.1.0","html_url":"x"}"#;
        assert_eq!(interpret_response("200", body, "1.1.0"), UpdateCheck::UpToDate);
        assert_eq!(interpret_response("200", body, "1.2.0"), UpdateCheck::UpToDate);
    }

    #[test]
    fn no_published_release_is_not_an_error() {
        assert_eq!(interpret_response("404", "{}", "1.1.0"), UpdateCheck::NoReleases);
    }

    #[test]
    fn bad_answers_explain_themselves() {
        assert!(matches!(interpret_response("500", "", "1.1.0"), UpdateCheck::Failed(_)));
        assert!(matches!(interpret_response("200", "not json", "1.1.0"), UpdateCheck::Failed(_)));
        let odd_tag = r#"{"tag_name":"nightly"}"#;
        assert!(matches!(interpret_response("200", odd_tag, "1.1.0"), UpdateCheck::Failed(_)));
    }
}
