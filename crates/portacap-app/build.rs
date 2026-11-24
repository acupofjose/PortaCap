//! Build script for the PortaCap app.
//!
//! Two jobs:
//! - Records build facts (git commit, build date, profile) as environment variables for the
//!   About window, so a bug report can say exactly which build it came from.
//! - On macOS, embeds a small `Info.plist` into the executable's `__TEXT,__info_plist` section.
//!   Outside an app bundle (`cargo run`), macOS takes the name it shows in the menu bar from
//!   that section; without it the menu bar shows the executable name, lower-case "portacap".
//!   Changing the process name at run time (`NSProcessInfo.processName`) is not enough on
//!   macOS 26: Launch Services has already registered the name by then. Inside the bundle the
//!   bundle's own `Info.plist` wins, so this changes nothing for releases.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    watch_git_head();
    println!("cargo:rustc-env=PORTACAP_GIT_COMMIT={}", git_commit());
    println!("cargo:rustc-env=PORTACAP_BUILD_DATE={}", build_date());
    let profile = std::env::var("PROFILE").unwrap_or_else(|_| "unknown".to_string());
    println!("cargo:rustc-env=PORTACAP_BUILD_PROFILE={profile}");

    let is_macos = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "macos");
    if is_macos {
        embed_info_plist();
    }
}

/// Rebuilds when the checked-out commit changes, so the About window never shows a stale hash.
fn watch_git_head() {
    let git_dir = Path::new("../../.git");
    let head = git_dir.join("HEAD");
    if !head.exists() {
        return;
    }
    println!("cargo:rerun-if-changed={}", head.display());
    let Ok(contents) = std::fs::read_to_string(&head) else { return };
    if let Some(reference) = contents.trim().strip_prefix("ref: ") {
        println!("cargo:rerun-if-changed={}", git_dir.join(reference).display());
    }
}

/// Short hash of the commit being built, with "-dirty" for uncommitted changes, or "unknown"
/// when git is not available (for example a source tarball).
fn git_commit() -> String {
    let Some(hash) = run_git(&["rev-parse", "--short=10", "HEAD"]) else {
        return "unknown".to_string();
    };
    let is_dirty = run_git(&["status", "--porcelain", "--untracked-files=no"])
        .is_some_and(|status| !status.is_empty());
    if is_dirty { format!("{hash}-dirty") } else { hash }
}

/// Runs git and returns its trimmed output, or `None` if it failed.
fn run_git(arguments: &[&str]) -> Option<String> {
    let output = Command::new("git").args(arguments).output().ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Today's date in UTC as `YYYY-MM-DD`. `SOURCE_DATE_EPOCH` wins, for reproducible builds.
fn build_date() -> String {
    let seconds = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .or_else(|| SystemTime::now().duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs()))
        .unwrap_or(0);
    let (year, month, day) = civil_date(seconds / 86_400);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Converts days since 1970-01-01 to a calendar date.
/// Algorithm from <https://howardhinnant.github.io/date_algorithms.html#civil_from_days>.
fn civil_date(days_since_epoch: u64) -> (u64, u64, u64) {
    let shifted = days_since_epoch + 719_468;
    let era = shifted / 146_097;
    let day_of_era = shifted % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

/// Writes the plist into `OUT_DIR` and asks the linker to put it in `__TEXT,__info_plist`.
fn embed_info_plist() {
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>PortaCap</string>
    <key>CFBundleDisplayName</key>
    <string>PortaCap</string>
    <key>CFBundleShortVersionString</key>
    <string>{version}</string>
</dict>
</plist>
"#
    );
    let Ok(out_dir) = std::env::var("OUT_DIR") else { return };
    let path = PathBuf::from(out_dir).join("Info.plist");
    if let Err(error) = std::fs::write(&path, plist) {
        println!("cargo:warning=could not write the embedded Info.plist: {error}");
        return;
    }
    // Only the `portacap` binary needs it; tests are fine either way.
    println!("cargo:rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__info_plist,{}", path.display());
}
