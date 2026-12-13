//! Task DK-3 -- the `clean --report` CSV writer. Requirements: plan R6 (one row per reported
//! box: file name, original-space rect, OCR text, and exactly ONE extra field `kind` after the
//! §12.6 columns), R7 (the `ocr` report is unchanged), and the maintainer's decisions of
//! 2026-12-13: columns exactly `filename,startx,starty,endx,endy,text,kind`, kind values
//! `balloon` / `free_text` only (decisions 1, 2), and a row whose OCR read failed carries an
//! EMPTY text field (decision 3). Every expected string is a hand-written literal (cookbook
//! rule 7).
//!
//! FROZEN once committed.

use pc_core::{BlockKind, PageReport, Rect, ReportRow};
use pc_export::ocr_report::{write_report_csv, CSV_HEADER, REPORT_CSV_HEADER};
use std::path::PathBuf;

fn row(rect: (i32, i32, i32, i32), text: &str, kind: BlockKind) -> ReportRow {
    ReportRow {
        rect: Rect::new(rect.0, rect.1, rect.2, rect.3),
        text: text.to_string(),
        kind,
    }
}

#[test]
// R6 ("only one extra field"): the report header is §12.6's header plus `,kind`, by literal,
// and §12.6's own header is untouched (R7). Red if a column is added, renamed or reordered, or
// if the `ocr` header is edited to match.
fn the_report_header_is_the_ocr_header_plus_one_kind_column() {
    assert_eq!(
        REPORT_CSV_HEADER,
        "filename,startx,starty,endx,endy,text,kind"
    );
    assert_eq!(CSV_HEADER, "filename,startx,starty,endx,endy,text");
}

#[test]
// R6: two pages, three rows, both kind spellings, in the given order; file name only (not the
// directory); `\n` terminators and one trailing newline. Literal output. Red on a swapped
// coordinate, a missing kind, a full path, or reordered rows.
fn rows_carry_file_name_rect_text_and_kind_in_the_given_order() {
    let pages = vec![
        PageReport {
            original: PathBuf::from("/in/dir/p01.png"),
            rows: vec![
                row((10, 20, 30, 40), "hello", BlockKind::Balloon),
                row((50, 60, 70, 80), "BOOM", BlockKind::FreeText),
            ],
        },
        PageReport {
            original: PathBuf::from("/in/dir/p02.jpg"),
            rows: vec![row((1, 2, 3, 4), "x", BlockKind::Balloon)],
        },
    ];
    assert_eq!(
        write_report_csv(&pages),
        "filename,startx,starty,endx,endy,text,kind\n\
         p01.png,10,20,30,40,hello,balloon\n\
         p01.png,50,60,70,80,BOOM,free_text\n\
         p02.jpg,1,2,3,4,x,balloon\n"
    );
}

#[test]
// R6 (same RFC 4180 minimal quoting as §16.11 item 12): a text with a comma, a double quote and
// a newline is quoted with the quote doubled; the kind column is never quoted. Literal output.
// Red if quoting is skipped (the row would gain columns) or applied to `kind`.
fn text_is_quoted_like_the_ocr_report_and_kind_is_never_quoted() {
    let pages = vec![PageReport {
        original: PathBuf::from("p.png"),
        rows: vec![row((0, 0, 1, 1), "a,\"b\"\nc", BlockKind::Balloon)],
    }];
    assert_eq!(
        write_report_csv(&pages),
        "filename,startx,starty,endx,endy,text,kind\np.png,0,0,1,1,\"a,\"\"b\"\"\nc\",balloon\n"
    );
}

#[test]
// R6 edge cases, mirroring §16.11 item 12's "no OCR was run must not look like OCR found
// nothing": no page at all renders "" (no header); pages that were processed but have no row
// render the header alone. Red if either case is conflated with the other.
fn no_page_renders_nothing_and_pages_without_rows_render_the_header_only() {
    assert_eq!(write_report_csv(&[]), "");
    let empty = vec![PageReport {
        original: PathBuf::from("p.png"),
        rows: vec![],
    }];
    assert_eq!(
        write_report_csv(&empty),
        "filename,startx,starty,endx,endy,text,kind\n"
    );
}

#[test]
// Maintainer decision 3 (a box whose report OCR read failed is still a row, with EMPTY text,
// DEVIATION(9)-style fail-open): an empty text renders as an empty, UNQUOTED field (RFC 4180
// minimal quoting quotes only `,`, `"`, CR, LF), so the row still has exactly seven fields, and
// the kind is still written. Literal output. Red if an empty-text row is skipped, quoted as
// `""`, or loses a column.
fn an_empty_text_row_is_kept_with_an_empty_unquoted_field() {
    let pages = vec![PageReport {
        original: PathBuf::from("/in/p.png"),
        rows: vec![
            row((5, 6, 7, 8), "", BlockKind::FreeText),
            row((9, 10, 11, 12), "", BlockKind::Balloon),
        ],
    }];
    assert_eq!(
        write_report_csv(&pages),
        "filename,startx,starty,endx,endy,text,kind\n\
         p.png,5,6,7,8,,free_text\n\
         p.png,9,10,11,12,,balloon\n"
    );
}

#[test]
// R6 (same RFC 4180 minimal quoting as §16.11 item 12, applied to the file name too): an input
// whose file name contains a comma and a double quote is written quoted, with the quote
// doubled, so the row keeps exactly seven fields. Literal output. Red if the filename column
// is written unquoted (the row would gain a column).
fn a_file_name_with_a_comma_or_quote_is_quoted() {
    let pages = vec![PageReport {
        original: PathBuf::from("/in/a,b\"c.png"),
        rows: vec![row((0, 0, 1, 1), "x", BlockKind::Balloon)],
    }];
    assert_eq!(
        write_report_csv(&pages),
        "filename,startx,starty,endx,endy,text,kind\n\"a,b\"\"c.png\",0,0,1,1,x,balloon\n"
    );
}
