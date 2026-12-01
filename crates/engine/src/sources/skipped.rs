//! Reading past a row the app doesn't understand (`src/engine/sources/skipped.ts`). A service's page lists
//! rows the app reads one by one (a term's bill, a course, a curriculum); a new kind of row the service
//! starts showing some Students shouldn't make the whole page unreadable. That row is left out and kept,
//! with what it shows and what didn't fit, so the screens can say so; the rest of the page still reads.
//!
//! What holds the rows stays strict: a table that's gone, its columns, a heading the rows under it belong
//! to. And a list with more rows the app didn't understand than rows it did isn't odd rows: the list itself
//! changed, and that's "SIX changed something". A row the app can place, with only a detail it can't read,
//! is kept with that detail blank (`blanked`, ADR 0009 and 0011).

use crate::errors::{EngineError, ErrorKind};
use edunex_core::models::SkippedRow;
use std::cell::RefCell;

/// Enough of a row to find it on the service's page.
const ROW_LENGTH: usize = 120;

/// What a row shows, as kept: whitespace collapsed, cut to [`ROW_LENGTH`] (UTF-16 units, as TS counts).
pub fn row_text(row: &str) -> String {
    let text = crate::html::clean(row);
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.len() <= ROW_LENGTH {
        return text;
    }
    let mut cut = String::from_utf16_lossy(&units[..ROW_LENGTH - 1]);
    cut.push('…');
    cut
}

/// The rows a read left out, across its page's lists. Shared by reference while a page is read, as TS
/// shares its `Skipped`; the readers are single-threaded, so a `RefCell`.
#[derive(Debug, Default)]
pub struct Skipped {
    rows: RefCell<Vec<SkippedRow>>,
}

impl Skipped {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn rows(&self) -> Vec<SkippedRow> {
        self.rows.borrow().clone()
    }

    pub fn into_rows(self) -> Vec<SkippedRow> {
        self.rows.into_inner()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.borrow().is_empty()
    }

    /// Whether a row was already noted with this reason.
    pub fn has_why(&self, why: &str) -> bool {
        self.rows.borrow().iter().any(|row| row.why == why)
    }

    /// A row read but with a detail it couldn't: kept with that detail blank, noted like a row left out so
    /// the screens say which row to check. It doesn't count as left out.
    pub fn blanked(&self, row: &str, why: &str) {
        self.rows.borrow_mut().push(SkippedRow {
            row: row_text(row),
            why: why.to_string(),
            blank: Some(true),
        });
    }

    fn left_out(&self, row: &str, why: &str) {
        self.rows.borrow_mut().push(SkippedRow {
            row: row_text(row),
            why: why.to_string(),
            blank: None,
        });
    }

    /// A list whose rows are read one by one with [`SkipList::item`]; [`SkipList::done`] after the last.
    pub fn list(&self) -> SkipList<'_> {
        SkipList {
            into: self,
            read: 0,
            left: 0,
            first: None,
        }
    }

    /// Each of `items`, read with `read`; one it doesn't understand is left out. `row`: what it shows.
    pub fn each<I, T>(
        &self,
        items: impl IntoIterator<Item = I>,
        row: impl Fn(&I) -> String,
        mut read: impl FnMut(&I) -> Result<T, EngineError>,
    ) -> Result<Vec<T>, EngineError> {
        let mut list = self.list();
        let mut out = Vec::new();
        for item in items {
            if let Some(value) = list.item_with(|| row(&item), || read(&item))? {
                out.push(value);
            }
        }
        list.done()?;
        Ok(out)
    }
}

pub struct SkipList<'a> {
    into: &'a Skipped,
    read: usize,
    left: usize,
    first: Option<EngineError>,
}

impl SkipList<'_> {
    /// One row: what `read` returns, or None when it failed with VendorChanged, the row then kept as left
    /// out. Any other error isn't the row's: it goes on.
    pub fn item<T>(
        &mut self,
        row: &str,
        read: impl FnOnce() -> Result<T, EngineError>,
    ) -> Result<Option<T>, EngineError> {
        self.item_with(|| row.to_string(), read)
    }

    /// `item`, with what the row shows worked out only when it's left out.
    pub fn item_with<T>(
        &mut self,
        row: impl FnOnce() -> String,
        read: impl FnOnce() -> Result<T, EngineError>,
    ) -> Result<Option<T>, EngineError> {
        match read() {
            Ok(value) => {
                self.read += 1;
                Ok(Some(value))
            }
            Err(error) if error.is(ErrorKind::VendorChanged) => {
                self.left += 1;
                self.into.left_out(&row(), &error.message);
                self.first.get_or_insert(error);
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// After the last row: when fewer were understood than left out, the list changed, not a row (the
    /// first row's reason is the error).
    pub fn done(self) -> Result<(), EngineError> {
        match self.first {
            Some(first) if self.left > self.read => Err(first),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn odd(what: &str) -> EngineError {
        EngineError::new(ErrorKind::VendorChanged, what)
    }

    #[test]
    fn a_row_it_cant_read_is_left_out_and_the_rest_still_read() {
        let skipped = Skipped::new();
        let read = skipped
            .each(
                ["a", "?", "b"],
                |row| format!("  row   {row} "),
                |row| {
                    if *row == "?" {
                        Err(odd("odd"))
                    } else {
                        Ok(*row)
                    }
                },
            )
            .unwrap();
        assert_eq!(read, ["a", "b"]);
        let rows = skipped.rows();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].row, "row ?");
        assert_eq!(rows[0].why, "odd");
        assert_eq!(rows[0].blank, None);
    }

    #[test]
    fn more_left_out_than_read_is_the_list_changing() {
        let skipped = Skipped::new();
        let error = skipped
            .each(
                ["?1", "?2", "a"],
                |row| row.to_string(),
                |row| {
                    if row.starts_with('?') {
                        Err(odd(row))
                    } else {
                        Ok(*row)
                    }
                },
            )
            .unwrap_err();
        assert_eq!(error.message, "?1");
    }

    #[test]
    fn another_error_is_not_the_rows() {
        let skipped = Skipped::new();
        let error = skipped
            .each(
                ["a"],
                |row| row.to_string(),
                |_| Err::<(), _>(EngineError::unreachable("gone")),
            )
            .unwrap_err();
        assert!(error.is(ErrorKind::Offline));
        assert!(skipped.is_empty());
    }

    #[test]
    fn a_long_row_is_cut_as_typescript_cuts_it() {
        let long = "é".repeat(130);
        let cut = row_text(&long);
        assert_eq!(cut.chars().count(), 120);
        assert!(cut.ends_with('…'));
    }
}
