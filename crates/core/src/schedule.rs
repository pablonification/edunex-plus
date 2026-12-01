//! Jadwal's day, as far as the phone's screen reasons with it: where in the day a moment falls
//! (`minuteOfDay` in `src/core/schedule.ts`), the hours the day shows (`hoursOf` in
//! `mobile/src/screens/schedule/day.tsx`) and the minute it opens at (`openAt` in `schedule-screen.tsx`).
//! The rest of `schedule.ts` (the week's grid, its days and their classes) isn't ported yet.

const WIB: f64 = 7.0 * 3_600_000.0;
const DAY: f64 = 86_400_000.0;
const MINUTE: f64 = 60_000.0;

/// JavaScript's `Math.round`: halves go up.
fn round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// The WIB minute of the day a moment falls on (`(ms + WIB) % DAY`, as JavaScript's `%` keeps the sign).
pub fn minute_of_day(ms: f64) -> f64 {
    round(((ms + WIB) % DAY) / MINUTE)
}

/// Something on the day with a start and an end (ms): a class, a meeting outside class, one Edunex announced.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Block {
    pub start: f64,
    pub end: f64,
}

/// Each block as (first minute, last minute) of the day.
fn spans(blocks: &[Block]) -> Vec<(f64, f64)> {
    blocks
        .iter()
        .map(|b| {
            let start = minute_of_day(b.start);
            (start, start + (b.end - b.start) / MINUTE)
        })
        .collect()
}

/// The hours the day shows, `from` to `to` (0-24): 08:00 to 17:00 at least, an hour more above a block in
/// its first half hour so it shows whole under the strip.
pub fn hours_of(blocks: &[Block]) -> (f64, f64) {
    let spans = spans(blocks);
    let first = spans
        .iter()
        .map(|(start, _)| (start / 60.0).floor())
        .fold(8.0, f64::min);
    let from = if spans.iter().any(|(start, _)| *start < first * 60.0 + 30.0) {
        first - 1.0
    } else {
        first
    }
    .max(0.0);
    let to = spans
        .iter()
        .map(|(_, end)| (end / 60.0).ceil())
        .fold(17.0, f64::max);
    (from, to.min(24.0))
}

/// The minute the day opens at. Today: at the class on now or next, or at the now-line when that comes first,
/// 20 minutes above it (never on empty hours before both). Another day: 20 minutes before its first block.
/// Never inside a block: one the top would cut is shown whole, from 20 minutes before it. `now` is the
/// app's clock, the one the now-line reads (the demo's isn't the phone's).
pub fn open_at(blocks: &[Block], day: &str, today: &str, now: f64) -> f64 {
    let spans = spans(blocks);
    let first = spans
        .iter()
        .map(|(start, _)| *start)
        .fold(f64::INFINITY, f64::min);
    let minute = minute_of_day(now);
    let ahead = spans
        .iter()
        .filter(|(_, end)| *end > minute)
        .map(|(start, _)| *start)
        .fold(f64::INFINITY, f64::min);
    let mut target = if day == today {
        minute.min(if ahead.is_finite() { ahead } else { minute }) - 20.0
    } else if first.is_finite() {
        first - 20.0
    } else {
        hours_of(blocks).0 * 60.0
    };
    loop {
        let cut = spans
            .iter()
            .filter(|(start, end)| *start < target && target < *end)
            .map(|(start, _)| *start)
            .fold(f64::INFINITY, f64::min);
        if !cut.is_finite() {
            return target;
        }
        target = cut - 20.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-10-08 00:00 WIB.
    const MIDNIGHT: f64 = 1_791_392_400_000.0;

    fn block(from: f64, minutes: f64) -> Block {
        let start = MIDNIGHT + from * 60_000.0;
        Block {
            start,
            end: start + minutes * 60_000.0,
        }
    }

    #[test]
    fn opens_today_above_the_class_on_now_and_another_day_above_its_first() {
        // 07:00-09:30 and 10:00-11:40; now is 08:12.
        let day = [block(420.0, 150.0), block(600.0, 100.0)];
        let now = MIDNIGHT + 492.0 * 60_000.0;
        assert_eq!(open_at(&day, "2026-10-08", "2026-10-08", now), 400.0);
        assert_eq!(open_at(&day, "2026-10-09", "2026-10-08", now), 400.0);
        // Nothing on the day: its first hour.
        assert_eq!(open_at(&[], "2026-10-09", "2026-10-08", now), 480.0);
        assert_eq!(hours_of(&day), (6.0, 17.0));
        assert_eq!(minute_of_day(now), 492.0);
    }
}
