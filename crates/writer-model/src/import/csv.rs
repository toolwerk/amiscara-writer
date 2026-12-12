//! Reads CSV text: a head row and rows of cells, separated by `,`, `;` or a tab. A cell in
//! double quotes may hold the separator, line breaks and `""` for one quote.

/// Most rows under the head row.
pub const MAX_CSV_ROWS: usize = 10_000;
/// Most columns.
pub const MAX_CSV_COLUMNS: usize = 200;

/// Longest head of a column in characters; a longer one is cut.
pub(crate) const MAX_HEADER_CHARS: usize = 80;

/// A CSV file as read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Table {
    pub delimiter: char,
    /// Heads of the columns; one without text is called `Spalte n`.
    pub headers: Vec<String>,
    pub rows: Vec<Row>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    /// 1-based line of the file the row begins in.
    pub line: usize,
    /// One cell per column, without blanks at the edges.
    pub cells: Vec<String>,
}

/// The separator of `head`: the one of `,`, `;` and tab that stands most often outside
/// quotes, of two equally frequent ones not the comma (it also stands in texts), a comma
/// if none does.
fn delimiter(head: &str) -> char {
    let mut counts = [0usize; 3];
    let mut quoted = false;
    for c in head.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => counts[0] += 1,
            ';' if !quoted => counts[1] += 1,
            '\t' if !quoted => counts[2] += 1,
            _ => {}
        }
    }
    let mut best = (',', counts[0]);
    for (c, count) in [(';', counts[1]), ('\t', counts[2])] {
        if count > 0 && count >= best.1 {
            best = (c, count);
        }
    }
    best.0
}

/// Ends a row: `cell` is its last cell. A row without any text is none.
fn finish(
    records: &mut Vec<(usize, Vec<String>)>,
    cells: &mut Vec<String>,
    cell: &mut String,
    start: usize,
) {
    cells.push(cell.trim().to_owned());
    cell.clear();
    if cells.iter().any(|c| !c.is_empty()) {
        records.push((start, std::mem::take(cells)));
    } else {
        cells.clear();
    }
}

/// Reads `text` as CSV.
///
/// # Errors
///
/// A German sentence: no head row, a quote that is not closed, a row with more cells
/// than the head row, or more rows or columns than the limits.
pub(crate) fn read(text: &str) -> Result<Table, String> {
    let head = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    if head.is_empty() {
        return Err("Die Datei hat keine Kopfzeile.".into());
    }
    let delimiter = delimiter(head);
    let mut records: Vec<(usize, Vec<String>)> = Vec::new();
    let mut cells: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    // Whether the cell began with a quote and that quote is closed.
    let mut closed = false;
    // Whether the cell holds only blanks so far; kept here so that no cell is read again
    // for every quote in it.
    let mut blank = true;
    let mut line = 1;
    let mut start = 1;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    cell.push('"');
                }
                '"' => {
                    quoted = false;
                    closed = true;
                }
                '\r' if chars.peek() == Some(&'\n') => {}
                '\n' | '\r' => {
                    line += 1;
                    cell.push('\n');
                }
                c => cell.push(c),
            }
            continue;
        }
        match c {
            '"' if blank && !closed => {
                cell.clear();
                quoted = true;
            }
            c if c == delimiter => {
                cells.push(cell.trim().to_owned());
                cell.clear();
                closed = false;
                blank = true;
                if cells.len() > MAX_CSV_COLUMNS {
                    return Err(format!(
                        "Zeile {start} hat mehr als {MAX_CSV_COLUMNS} Spalten."
                    ));
                }
            }
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                finish(&mut records, &mut cells, &mut cell, start);
                closed = false;
                blank = true;
                line += 1;
                start = line;
                if records.len() > MAX_CSV_ROWS + 1 {
                    return Err(format!(
                        "Die Datei hat mehr als {MAX_CSV_ROWS} Zeilen unter der Kopfzeile."
                    ));
                }
            }
            c => {
                blank &= c.is_whitespace();
                cell.push(c);
            }
        }
    }
    if quoted {
        return Err(format!(
            "In Zeile {start} beginnt ein Anführungszeichen, das nicht geschlossen wird."
        ));
    }
    finish(&mut records, &mut cells, &mut cell, start);
    if records.len() > MAX_CSV_ROWS + 1 {
        return Err(format!(
            "Die Datei hat mehr als {MAX_CSV_ROWS} Zeilen unter der Kopfzeile."
        ));
    }
    let mut records = records.into_iter();
    let Some((_, head)) = records.next() else {
        return Err("Die Datei hat keine Kopfzeile.".into());
    };
    if head.len() > MAX_CSV_COLUMNS {
        return Err(format!(
            "Die Kopfzeile hat mehr als {MAX_CSV_COLUMNS} Spalten."
        ));
    }
    let headers: Vec<String> = head
        .into_iter()
        .enumerate()
        .map(|(i, h)| {
            // Shown in the mapping and written before every cell that goes to the
            // prose, so it is short and on one line.
            let head: String = crate::one_line(&h)
                .trim()
                .chars()
                .take(MAX_HEADER_CHARS)
                .collect();
            if head.is_empty() {
                format!("Spalte {}", i + 1)
            } else {
                head
            }
        })
        .collect();
    let mut rows = Vec::new();
    for (line, mut cells) in records {
        if cells.len() > headers.len() {
            if cells[headers.len()..].iter().any(|c| !c.is_empty()) {
                return Err(format!(
                    "Zeile {line} hat mehr Zellen als die Kopfzeile Spalten."
                ));
            }
            cells.truncate(headers.len());
        }
        cells.resize(headers.len(), String::new());
        rows.push(Row { line, cells });
    }
    Ok(Table {
        delimiter,
        headers,
        rows,
    })
}

#[cfg(test)]
mod tests {
    use super::{MAX_CSV_COLUMNS, MAX_CSV_ROWS, read};

    #[test]
    fn cells_with_quotes_separators_and_line_breaks() {
        let table = read(
            "\u{20}\"Name\",Alter,\"Notiz\"\r\n\"Merle, die Ältere\",41,\"sagt \"\"nein\"\"\nund geht\"\n\nKai,,\n",
        )
        .expect("table");
        assert_eq!(table.delimiter, ',');
        assert_eq!(table.headers, ["Name", "Alter", "Notiz"]);
        let rows: Vec<_> = table
            .rows
            .iter()
            .map(|r| (r.line, r.cells.clone()))
            .collect();
        assert_eq!(
            rows,
            [
                (
                    2,
                    vec![
                        "Merle, die Ältere".to_owned(),
                        "41".to_owned(),
                        "sagt \"nein\"\nund geht".to_owned()
                    ]
                ),
                (5, vec!["Kai".to_owned(), String::new(), String::new()]),
            ]
        );
    }

    #[test]
    fn the_separator_comes_from_the_head_row() {
        let table = read("Name;Ort, Land\nMerle;Mole, Küste\n").expect("table");
        assert_eq!(table.delimiter, ';');
        assert_eq!(table.rows[0].cells, ["Merle", "Mole, Küste"]);
        let table = read("Name\tOrt\nMerle\tMole\n").expect("table");
        assert_eq!(table.delimiter, '\t');
        assert_eq!(table.rows[0].cells, ["Merle", "Mole"]);
    }

    #[test]
    fn short_rows_are_filled_and_empty_heads_named() {
        let table = read("Name,,Ort\nMerle\nKai,x,Mole,,\n").expect("table");
        assert_eq!(table.headers, ["Name", "Spalte 2", "Ort"]);
        assert_eq!(table.rows[0].cells, ["Merle", "", ""]);
        assert_eq!(table.rows[1].cells, ["Kai", "x", "Mole"]);
    }

    #[test]
    fn what_cannot_be_read_is_refused_with_its_line() {
        assert!(read("").expect_err("empty").contains("Kopfzeile"));
        assert!(read(" \n\n").expect_err("blank").contains("Kopfzeile"));
        let open = read("Name,Text\nMerle,\"offen\n").expect_err("open quote");
        assert!(open.contains("Zeile 2"), "{open}");
        let wide = read("Name,Ort\nMerle,Mole,zu viel\n").expect_err("too many cells");
        assert!(wide.contains("Zeile 2"), "{wide}");
    }

    #[test]
    fn many_quotes_in_a_cell_are_read_once() {
        // Each quote behind the letter used to read the blanks before it again.
        let text = format!("Name,x\n{}a{}\n", " ".repeat(300_000), "\"".repeat(300_000));
        let start = std::time::Instant::now();
        let table = read(&text).expect("table");
        assert_eq!(table.rows[0].cells[0].len(), 300_001);
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }

    #[test]
    fn limits_of_rows_and_columns() {
        let mut text = String::from("Name\n");
        for i in 0..MAX_CSV_ROWS {
            text.push_str(&format!("n{i}\n"));
        }
        assert_eq!(read(&text).expect("at the limit").rows.len(), MAX_CSV_ROWS);
        text.push_str("einer mehr\n");
        assert!(read(&text).expect_err("rows").contains("mehr als"));

        let head = vec!["s"; MAX_CSV_COLUMNS].join(",");
        assert_eq!(
            read(&format!("{head}\n"))
                .expect("at the limit")
                .headers
                .len(),
            MAX_CSV_COLUMNS
        );
        assert!(
            read(&format!("{head},s\n"))
                .expect_err("columns")
                .contains("Spalten")
        );
    }
}
