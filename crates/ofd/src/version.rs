// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: 2000-2012 Free Software Foundation Europe e.V.
// SPDX-FileCopyrightText: 2010-2017 Planets Communications B.V.
// SPDX-FileCopyrightText: 2012-2026 Bareos GmbH & Co. KG
// SPDX-FileCopyrightText: 2026 Jörg Bernau <contact@onesimus.io>
//! Version strings of the File Daemon (lib/version.cc kBareosVersionStrings).

/// kBareosVersionStrings.Full
pub const FULL: &str = env!("CARGO_PKG_VERSION");
/// kBareosVersionStrings.Date: the build date (`%d %B %Y`, daemon-crate's
/// build script, SOURCE_DATE_EPOCH for reproducible builds). It was fixed to
/// "17 October 2026" before, so every job report showed that date.
pub const DATE: &str = daemon_crate::version::BUILD_DATE;

/// kBareosVersionStrings.ShortDate (`%d%b%y`) of [`DATE`]: "27 November 2026" → "27Nov26".
pub fn short_date() -> String {
    short_of(DATE)
}

/// `%d%b%y` of a `%d %B %Y` date.
fn short_of(date: &str) -> String {
    let mut parts = date.split_whitespace();
    let (Some(day), Some(month), Some(year)) = (parts.next(), parts.next(), parts.next()) else { return date.to_string() };
    let month: String = month.chars().take(3).collect();
    let year = year.get(year.len().saturating_sub(2)..).unwrap_or(year);
    format!("{day}{month}{year}")
}

fn os_release(key: &str) -> Option<String> {
    let text = std::fs::read_to_string("/etc/os-release").ok()?;
    text.lines()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
        .map(|v| v.trim_matches('"').to_string())
}

/// GetOsInfo(): the distribution name ("Debian GNU/Linux 13 (trixie)").
pub fn os_info() -> String {
    os_release("PRETTY_NAME").unwrap_or_else(|| std::env::consts::OS.to_string())
}

/// BAREOS_PLATFORM ("debian")
pub fn platform() -> String {
    os_release("ID").unwrap_or_else(|| std::env::consts::OS.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_date_like_bareos() {
        assert_eq!(short_of("27 November 2026"), "27Nov26");
        assert_eq!(short_of("07 May 2027"), "07May27");
        assert!(DATE.split_whitespace().count() == 3, "{DATE}");
    }
}
