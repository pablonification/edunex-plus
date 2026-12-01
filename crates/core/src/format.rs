//! Human-friendly times and numbers in the Student's language (`makeFormat` in `src/core/format.ts`):
//! "Besok, 23:59 · dalam 6 jam", never a raw timestamp. `now` is passed in so screens and tests agree on
//! the moment; the zone is the computer's own, given as its offset from UTC at an instant.

use crate::intl::{self, RelativeUnit};
use crate::js;
use crate::strings::{Lang, Var, translate};

const DAY: f64 = 86_400_000.0;
const WIB: f64 = 7.0 * 3_600_000.0;

/// JavaScript's `Math.round`.
fn round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// The app's words for times, in one language, at one moment, in one zone.
pub struct Format {
    lang: Lang,
    now: f64,
    /// ms east of UTC at an instant: the computer's zone.
    offset: Box<dyn Fn(f64) -> f64 + Send + Sync>,
}

/// Local wall-clock fields: (year, month 1-12, day, weekday 0 Sunday, hour, minute).
struct Local {
    month: usize,
    day: i64,
    weekday: usize,
    hour: i64,
    minute: i64,
}

impl Format {
    pub fn new(lang: Lang, now: f64, offset: impl Fn(f64) -> f64 + Send + Sync + 'static) -> Self {
        Self {
            lang,
            now,
            offset: Box::new(offset),
        }
    }

    /// On a computer set to WIB, as ITB's Students' are.
    pub fn wib(lang: Lang, now: f64) -> Self {
        Self::new(lang, now, |_| WIB)
    }

    fn t(&self, key: &str, vars: &[(&str, Var)]) -> String {
        translate(self.lang, key, vars)
    }

    fn local(&self, when: f64) -> Local {
        let (_, month, day, hour, minute, ..) =
            js::utc_fields(when + (self.offset)(when)).unwrap_or((1970, 1, 1, 0, 0, 0, 0));
        let days = ((when + (self.offset)(when)) / DAY).floor() as i64;
        Local {
            month: month as usize,
            day,
            weekday: (days + 4).rem_euclid(7) as usize,
            hour,
            minute,
        }
    }

    /// "08:00"
    pub fn time(&self, when: f64) -> String {
        let l = self.local(when);
        format!("{:02}:{:02}", l.hour, l.minute)
    }

    /// "08:00–09:30"
    pub fn time_range(&self, start: f64, end: f64) -> String {
        format!("{}–{}", self.time(start), self.time(end))
    }

    /// "Kamis" / "Thursday"
    pub fn weekday(&self, when: f64) -> String {
        intl::weekday(self.lang, self.local(when).weekday).into()
    }

    /// "Kam" / "Thu"
    pub fn weekday_short(&self, when: f64) -> String {
        intl::weekday_short(self.lang, self.local(when).weekday).into()
    }

    /// "8 Okt" / "8 Oct"
    pub fn day_month(&self, when: f64) -> String {
        let l = self.local(when);
        format!("{} {}", l.day, intl::month_short(self.lang, l.month))
    }

    /// Two days ("YYYY-MM-DD", WIB) as one span: "12–16 Okt", "30 Nov – 11 Des"; one day: "12 Okt".
    pub fn day_range(&self, first: &str, last: &str) -> String {
        let noon = |day: &str| {
            let n = |r: std::ops::Range<usize>| day.get(r).map_or(f64::NAN, js::number);
            js::date_utc(n(0..4), n(5..7) - 1.0, n(8..10), 12.0, 0.0, 0.0) - WIB
        };
        if first == last {
            return self.day_month(noon(first));
        }
        if first.get(..7) == last.get(..7) {
            let day = first.get(8..10).map_or(f64::NAN, js::number);
            format!(
                "{}–{}",
                js::number_to_string(day),
                self.day_month(noon(last))
            )
        } else {
            format!(
                "{} – {}",
                self.day_month(noon(first)),
                self.day_month(noon(last))
            )
        }
    }

    /// "Kamis, 8 Oktober" / "Thursday 8 October"
    pub fn date_long(&self, when: f64) -> String {
        let l = self.local(when);
        let (weekday, month) = (
            intl::weekday(self.lang, l.weekday),
            intl::month(self.lang, l.month),
        );
        match self.lang {
            Lang::Id => format!("{weekday}, {} {month}", l.day),
            Lang::En => format!("{weekday} {} {month}", l.day),
        }
    }

    /// The local midnight of the day holding `when`.
    fn start_of_day(&self, when: f64) -> f64 {
        let local = when + (self.offset)(when);
        let midnight = (local / DAY).floor() * DAY;
        midnight - (self.offset)(midnight - (self.offset)(when))
    }

    /// Whole days from today to that day: 0 today, 1 tomorrow, -1 yesterday.
    pub fn day_offset(&self, when: f64) -> f64 {
        round((self.start_of_day(when) - self.start_of_day(self.now)) / DAY)
    }

    /// "Hari ini" / "Besok" / "Kemarin", else "Kam, 8 Okt"
    pub fn relative_day(&self, when: f64) -> String {
        match self.day_offset(when) as i64 {
            0 => self.t("time.today", &[]),
            1 => self.t("time.tomorrow", &[]),
            -1 => self.t("time.yesterday", &[]),
            _ => format!("{}, {}", self.weekday_short(when), self.day_month(when)),
        }
    }

    /// A date and time, the one way the app writes it: "Besok, 23:59", "Jum, 13 Nov, 23:59".
    pub fn due_label(&self, when: f64) -> String {
        format!("{}, {}", self.relative_day(when), self.time(when))
    }

    /// "Hari ini, 15:00–23:59", "Kam, 12 Nov, 16:00–17:50".
    pub fn day_time_range(&self, start: f64, end: f64) -> String {
        format!(
            "{}, {}",
            self.relative_day(start),
            self.time_range(start, end)
        )
    }

    /// Mid-sentence, with its day only when it isn't today: "23:00", "besok, 23:00", "Sen, 12 Okt, 23:00".
    pub fn day_time(&self, when: f64) -> String {
        let day = match self.day_offset(when) as i64 {
            0 => return self.time(when),
            1 => self.t("time.tomorrowWord", &[]),
            -1 => self.t("time.yesterdayWord", &[]),
            _ => self.relative_day(when),
        };
        format!("{day}, {}", self.time(when))
    }

    /// Mid-sentence, always with its day: "hari ini, 20:16", "kemarin, 20:16", "Sen, 12 Okt, 20:16".
    pub fn day_time_word(&self, when: f64) -> String {
        let day = match self.day_offset(when) as i64 {
            0 => self.t("time.todayWord", &[]),
            1 => self.t("time.tomorrowWord", &[]),
            -1 => self.t("time.yesterdayWord", &[]),
            _ => self.relative_day(when),
        };
        format!("{day}, {}", self.time(when))
    }

    /// "dalam 6 jam" / "6 hours ago" / "baru saja"
    pub fn from_now(&self, when: f64) -> String {
        let diff = when - self.now;
        let abs = diff.abs();
        if abs < 60_000.0 {
            return self.t("time.justNow", &[]);
        }
        if abs < 3_600_000.0 {
            return intl::relative_time(self.lang, round(diff / 60_000.0), RelativeUnit::Minute);
        }
        if abs < DAY {
            return intl::relative_time(self.lang, round(diff / 3_600_000.0), RelativeUnit::Hour);
        }
        intl::relative_time(self.lang, self.day_offset(when), RelativeUnit::Day)
    }

    /// "18 mnt" / "1 jam 5 mnt"; "18 min" / "1h 05m"
    pub fn countdown(&self, when: f64) -> String {
        let minutes = round((when - self.now) / 60_000.0).max(0.0) as i64;
        let (h, m) = (minutes / 60, minutes % 60);
        match (self.lang, h) {
            (Lang::Id, 0) => format!("{m} mnt"),
            (Lang::Id, _) => format!("{h} jam {m} mnt"),
            (Lang::En, 0) => format!("{m} min"),
            (Lang::En, _) => format!("{h}h {m:02}m"),
        }
    }

    /// "Selamat pagi" … from the current hour.
    pub fn greeting(&self) -> String {
        let hour = self.local(self.now).hour;
        let key = match (self.lang, hour) {
            (Lang::Id, h) if h < 11 => "time.greeting.morning",
            (Lang::Id, h) if h < 15 => "time.greeting.midday",
            (Lang::Id, h) if h < 18 => "time.greeting.afternoon",
            (Lang::En, h) if h < 12 => "time.greeting.morning",
            (Lang::En, h) if h < 18 => "time.greeting.afternoon",
            _ => "time.greeting.evening",
        };
        self.t(key, &[])
    }

    /// SIX's term code "2026-1" → "Semester 1 2026/2027"; anything else as it is.
    pub fn term(&self, code: &str) -> String {
        let Some((year, half)) = code.split_once('-') else {
            return code.into();
        };
        if year.len() != 4
            || !year.bytes().all(|b| b.is_ascii_digit())
            || !matches!(half, "1" | "2" | "3")
        {
            return code.into();
        }
        let year: i64 = year.parse().unwrap();
        let years = Var::Str(format!("{year}/{}", year + 1));
        if half == "3" {
            self.t("term.short", &[("years", years)])
        } else {
            self.t(
                "term.label",
                &[("n", Var::Str(half.into())), ("years", years)],
            )
        }
    }

    /// "1,9 MB" / "1.9 MB"
    pub fn file_size(&self, bytes: f64) -> String {
        if bytes < 1024.0 {
            return format!("{} B", js::number_to_string(bytes));
        }
        if bytes < 1024.0 * 1024.0 {
            return format!("{} KB", js::number_to_string(round(bytes / 1024.0)));
        }
        format!(
            "{} MB",
            intl::number(self.lang, bytes / 1024.0 / 1024.0, 0, 1)
        )
    }

    /// A figure with exactly `digits` decimals: "3,26" / "3.26".
    pub fn number(&self, value: f64, digits: usize) -> String {
        intl::number(self.lang, value, digits, digits)
    }

    /// "UTS, Tugas, dan UAS" / "UTS, Tasks and UAS"; one item as it is.
    pub fn list(&self, items: &[&str]) -> String {
        intl::list_of(self.lang, items)
    }
}
