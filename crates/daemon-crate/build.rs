// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: 2000-2012 Free Software Foundation Europe e.V.
// SPDX-FileCopyrightText: 2010-2017 Planets Communications B.V.
// SPDX-FileCopyrightText: 2012-2026 Bareos GmbH & Co. KG
// SPDX-FileCopyrightText: 2026 Jörg Bernau <contact@onesimus.io>
//! Build script: writes the module and type tree for rustdoc
//! (`scripts/doc/module_tree.rs`, docs/wiki/dokumentation.md) and the build
//! date for [`version`](src/version.rs) (`ONESIMUS_DAEMON_BUILD_DATE`,
//! `%d %B %Y`, honouring `SOURCE_DATE_EPOCH` for reproducible builds).

include!("../../scripts/doc/module_tree.rs");
include!("../../scripts/build/rerun_on_commit.rs");

fn main() {
    write_module_tree();
    rerun_on_commit();
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    // computed here, not with `date(1)`: Windows has no such program (the
    // date was empty in Windows builds of ofd and osd)
    let epoch = std::env::var("SOURCE_DATE_EPOCH").ok().and_then(|e| e.trim().parse::<i64>().ok())
        .unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64).unwrap_or(0));
    println!("cargo:rustc-env=ONESIMUS_DAEMON_BUILD_DATE={}", utc_date(epoch));
}

/// `%d %B %Y` of a Unix time in UTC (`date -u "+%d %B %Y"`, C locale).
fn utc_date(epoch: i64) -> String {
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August",
        "September", "October", "November", "December"];
    // days since 1970-01-01 to the civil date (Howard Hinnant's days_from_civil, inverted)
    let z = epoch.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{day:02} {} {year}", MONTHS[(month - 1) as usize])
}
