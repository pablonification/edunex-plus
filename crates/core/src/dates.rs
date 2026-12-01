//! Dates in text written once and shown later in either language (`src/core/dates.ts`): the app's own words for
//! a day ("Kam, 8 Okt", "Thu, 8 Oct"), for both languages at once, on this computer's clock like the times next to
//! them; and the computer's own days ([`local_day_start`], [`same_local_day`]).
//!
//! The computer's zone is a [`Zone`]: its offset from UTC at an instant. ITB's Students' computers say WIB
//! ([`Zone::wib`]); the desktop passes the OS's own (`localtime_r`), the tests WIB, as vitest's `TZ` does.

use crate::intl;
use crate::js;
use crate::strings::Lang;
use std::fmt;
use std::sync::Arc;

const MINUTE: f64 = 60_000.0;
const HOUR: f64 = 60.0 * MINUTE;
const DAY: f64 = 24.0 * HOUR;
const WIB: f64 = 7.0 * HOUR;

/// This computer's zone: ms east of UTC at an instant.
#[derive(Clone)]
pub struct Zone(Arc<dyn Fn(f64) -> f64 + Send + Sync>);

impl Zone {
    pub fn new(offset: impl Fn(f64) -> f64 + Send + Sync + 'static) -> Zone {
        Zone(Arc::new(offset))
    }

    /// Western Indonesian Time, all year (ITB's, and the tests').
    pub fn wib() -> Zone {
        Zone::new(|_| WIB)
    }

    pub fn offset(&self, ms: f64) -> f64 {
        (self.0)(ms)
    }

    /// The local wall clock's fields: (year, month 1–12, day, weekday 0 Sunday, hour, minute).
    pub fn fields(&self, ms: f64) -> (i64, usize, i64, usize, i64, i64) {
        let local = ms + self.offset(ms);
        let (y, m, d, h, min, ..) = js::utc_fields(local).unwrap_or((1970, 1, 1, 0, 0, 0, 0));
        let weekday = ((local / DAY).floor() as i64 + 4).rem_euclid(7) as usize;
        (y, m as usize, d, weekday, h, min)
    }
}

impl Default for Zone {
    fn default() -> Zone {
        Zone::wib()
    }
}

impl fmt::Debug for Zone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Zone(+{}h now)", self.offset(0.0) / HOUR)
    }
}

/// "08:00" on this computer's clock.
pub fn clock(zone: &Zone, ms: f64) -> String {
    let (.., h, m) = zone.fields(ms);
    format!("{h:02}:{m:02}")
}

/// "08:00–09:40" on this computer's clock.
pub fn time_range(zone: &Zone, start: f64, end: f64) -> String {
    format!("{}–{}", clock(zone, start), clock(zone, end))
}

fn day_words(zone: &Zone, lang: Lang, ms: f64) -> String {
    let (_, month, day, weekday, ..) = zone.fields(ms);
    format!(
        "{}, {day} {}",
        intl::weekday_short(lang, weekday),
        intl::month_short(lang, month)
    )
}

/// ("Kam, 8 Okt", "Thu, 8 Oct"): the catalog's text picks `{dateId}` or `{dateEn}`.
pub fn date_vars(zone: &Zone, ms: f64) -> (String, String) {
    (day_words(zone, Lang::Id, ms), day_words(zone, Lang::En, ms))
}

/// ("Kamis", "Thursday").
pub fn weekday_vars(zone: &Zone, ms: f64) -> (String, String) {
    let (.., weekday, _, _) = zone.fields(ms);
    (
        intl::weekday(Lang::Id, weekday).to_string(),
        intl::weekday(Lang::En, weekday).to_string(),
    )
}

/// The same day on this computer's clock.
pub fn same_local_day(zone: &Zone, a: f64, b: f64) -> bool {
    let (ya, ma, da, ..) = zone.fields(a);
    let (yb, mb, db, ..) = zone.fields(b);
    (ya, ma, da) == (yb, mb, db)
}

/// The start of the day `days` days after the one holding `ms`, on this computer's clock (`localDayStart`).
pub fn local_day_start(zone: &Zone, ms: f64, days: i64) -> f64 {
    let local = ms + zone.offset(ms);
    let midnight = ((local / DAY).floor() + days as f64) * DAY;
    // The offset at that midnight, not at `ms`: a zone that changes its clock in between keeps its own midnight.
    let guess = midnight - zone.offset(midnight - zone.offset(ms));
    midnight - zone.offset(guess)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-10-08 08:12 WIB, a Thursday.
    const NOW: f64 = 1_791_421_920_000.0;

    #[test]
    fn says_a_day_in_both_languages() {
        let zone = Zone::wib();
        assert_eq!(
            date_vars(&zone, NOW),
            ("Kam, 8 Okt".into(), "Thu, 8 Oct".into())
        );
        assert_eq!(
            weekday_vars(&zone, NOW),
            ("Kamis".into(), "Thursday".into())
        );
        assert_eq!(clock(&zone, NOW), "08:12");
    }

    #[test]
    fn days_start_at_local_midnight() {
        let zone = Zone::wib();
        let midnight = 1_791_392_400_000.0;
        assert_eq!(local_day_start(&zone, NOW, 0), midnight);
        assert_eq!(local_day_start(&zone, NOW, 8), midnight + 8.0 * DAY);
        assert!(same_local_day(&zone, NOW, midnight));
        assert!(!same_local_day(&zone, NOW, midnight - 1.0));
        // Another zone, another midnight.
        let utc = Zone::new(|_| 0.0);
        // 08:12 WIB is 01:12 UTC the same date: UTC's midnight of 8 Oct.
        assert_eq!(local_day_start(&utc, NOW, 0), midnight + WIB);
    }
}
