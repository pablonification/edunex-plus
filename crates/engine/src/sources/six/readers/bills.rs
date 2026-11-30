//! UKT bills (`/keuangan`, "Status Keuangan", `readers/bills.ts`): per term the amount billed, the amount
//! paid and the last day to pay, or the instalments with their own days and amounts. A bill whose term it
//! can't read is left out; an amount, payment or deadline it can't read is left blank and the row noted.

use super::common::*;
use crate::html::{Node, parse};
use crate::sources::skipped::Skipped;
use edunex_core::models::{Bill, BillStatus, Instalment};
use regex::Regex;
use std::sync::LazyLock;

const HEADER: [&str; 5] = [
    "Semester",
    "Tagihan (Rp)",
    "Pembayaran (Rp)",
    "Batas Pembayaran",
    "Petunjuk",
];
/// A Student's Indonesian page wrote "Invoice (Rp)" and "Payment Due Date".
const COLUMNS: [Column; 4] = [
    required("term", &["Semester", "Term"]),
    column(
        "amount",
        &[
            "Tagihan (Rp)",
            "Tagihan",
            "Invoice (Rp)",
            "Invoice",
            "Bill (Rp)",
            "Bill",
        ],
    ),
    column(
        "paid",
        &[
            "Pembayaran (Rp)",
            "Pembayaran",
            "Payment (Rp)",
            "Payment",
            "Paid (Rp)",
            "Paid",
        ],
    ),
    column(
        "due",
        &["Batas Pembayaran", "Payment Due Date", "Due Date", "Due"],
    ),
];
/// The development fees some intakes pay once on entry (SPI, IPI): not a term's UKT.
const ONE_OFF: [&str; 2] = ["SPI", "IPI"];

static YEARS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([0-9]{4})\s*/\s*([0-9]{4})").unwrap());
static SEMESTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([123])(?-u:\b)").unwrap());

/// Oldest term first.
pub fn read_bills(html: &str, skipped: &Skipped) -> Result<Vec<Bill>> {
    let doc = parse(html);
    let page = open_page(&doc, "finance", skipped);
    // The bills table is the one with academic-year rows ("Tahun 2023 / 2024").
    let tables = doc
        .root()
        .find("table")
        .filter(|table| rows_of(table).iter().any(|row| row.has_class("warning")));
    if tables.len() != 1 {
        bail!(page, "no table of bills");
    }
    let mut rows = rows_of(tables.first().expect("one"));
    let header = if rows.is_empty() {
        None
    } else {
        Some(rows.remove(0))
    };
    let table = columns(
        &page,
        &header.map(|h| labels_of(&cells_of(h))).unwrap_or_default(),
        &COLUMNS,
        &HEADER,
        "the bills header",
    )?;

    let mut bills = Vec::new();
    let mut list = page.skipped.list();
    let mut year: Option<i64> = None;
    for row in rows {
        let cells = cells_of(row);
        if row.has_class("warning") {
            // A year holds the rows under it: one the app can't read would put them in the wrong year.
            let text = text_of(row);
            let years = YEARS.captures(&text);
            let (1, Some(years)) = (cells.len(), years) else {
                bail!(page, "year row \"{text}\" isn't readable");
            };
            year = years[1].parse().ok();
        } else if cells.len() == 1 {
            // A note across the table: nothing to read.
        } else if ONE_OFF
            .contains(&text_of(table.cell(&cells, "term").unwrap_or(cells[0])).as_str())
        {
            // A development fee paid once on entry: not a bill here.
        } else {
            let Some(of) = year else {
                bail!(page, "a bill row is out of place");
            };
            let bill = list.item_with(
                || row_text(&cells),
                || {
                    if width_of(&cells) != table.width {
                        bail!(page, "a bill row has {} cells", cells.len());
                    }
                    read_bill(&page, of, &table, &cells)
                },
            )?;
            bills.extend(bill);
        }
    }
    list.done()?;
    bills.sort_by(|a, b| a.term.cmp(&b.term));
    Ok(bills)
}

fn read_bill(page: &Page<'_>, year: i64, table: &Columns, cells: &[Node<'_>]) -> Result<Bill> {
    // "1 - Ganjil", "2 - Genap", "3 - Pendek": the number is the term's.
    let label = text_of(table.need(cells, "term")?);
    let Some(semester) = SEMESTER.captures(&label) else {
        bail!(page, "term \"{label}\" isn't readable");
    };
    let term = format!("{year}-{}", &semester[1]);
    let mut detail = details(page);
    // SIX can put how the bill is worked out in a small table under the amount: only the amount is read.
    let amount = detail.of_opt("amount", table.cell(cells, "amount"), |cell| {
        rupiah(
            page,
            &crate::html::clean(&cell.text_without("table")),
            &format!("bill of {term}"),
        )
    })?;
    let paid = detail.of_opt("paid", table.cell(cells, "paid"), |cell| {
        rupiah(page, &text_of(cell), &format!("payment of {term}"))
    })?;
    // An instalment it can't read blanks the whole deadline: a later one is never taken for the next due.
    let due = detail.of("due", table.cell(cells, "due"), |cell| {
        let instalments = read_instalments(page, &term, cell)?;
        let due_date = match instalments.last() {
            Some(last) => Some(last.due_date.clone()),
            None => day(page, &text_of(cell), &format!("deadline of {term}"))?,
        };
        Ok((instalments, due_date))
    })?;
    detail.note(|| row_text(cells));
    let (instalments, due_date) = due.unwrap_or_default();
    let due_at = due_date.as_deref().map(end_of_day_wib);

    // Billed against paid only when both are read: with either blank, whether it's paid isn't known.
    let status = if detail.blank("amount") {
        BillStatus::Unknown
    } else if let Some(amount) = amount {
        if detail.blank("paid") {
            BillStatus::Unknown
        } else if paid.unwrap_or(0.0) >= amount {
            BillStatus::Paid
        } else if paid.unwrap_or(0.0) > 0.0 {
            BillStatus::PartlyPaid
        } else {
            BillStatus::Unpaid
        }
    } else {
        BillStatus::NotBilled
    };
    let mut next_due_at = None;
    if matches!(status, BillStatus::Unpaid | BillStatus::PartlyPaid) {
        // The first instalment the payments so far don't cover.
        let mut covered = paid.unwrap_or(0.0);
        next_due_at = instalments
            .iter()
            .find(|instalment| {
                covered -= instalment.amount;
                covered < 0.0
            })
            .map(|i| i.due_at)
            .or(due_at);
    }
    Ok(Bill {
        term,
        amount,
        paid,
        status,
        due_date,
        due_at,
        instalments,
        next_due_at,
    })
}

/// Instalments sit in a small table inside the deadline cell: number, day, amount.
fn read_instalments(page: &Page<'_>, term: &str, cell: Node<'_>) -> Result<Vec<Instalment>> {
    let Some(table) = cell.find("table").first() else {
        return Ok(Vec::new());
    };
    rows_of(table)
        .into_iter()
        .map(|row| {
            let cells = cells_of(row);
            if cells.len() != 3 {
                bail!(page, "an instalment of {term} has {} cells", cells.len());
            }
            let due_date = day(page, &text_of(cells[1]), &format!("instalment of {term}"))?;
            let amount = rupiah(page, &text_of(cells[2]), &format!("instalment of {term}"))?;
            let (Some(due_date), Some(amount)) = (due_date, amount) else {
                bail!(page, "an instalment of {term} has no day or amount");
            };
            Ok(Instalment {
                number: int(page, &text_of(cells[0]), "instalment number")?,
                amount,
                due_at: end_of_day_wib(&due_date),
                due_date,
            })
        })
        .collect()
}
