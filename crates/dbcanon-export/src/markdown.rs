pub const NONE_MARKER: &str = "∅";
pub const EMPTY_CELL: &str = "—";

pub fn escape_cell(value: &str) -> String {
    let characters: Vec<char> = value.chars().collect();
    let last = characters.len().saturating_sub(1);
    let mut out = String::with_capacity(value.len() + 8);
    for (index, character) in characters.iter().enumerate() {
        match character {
            '\\' => out.push_str("\\\\"),
            '|' => out.push_str("\\|"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ' ' if index == 0 || index == last => out.push_str("\\s"),
            other => out.push(*other),
        }
    }
    if out == EMPTY_CELL || out == NONE_MARKER {
        out.insert(0, '\\');
    }
    out
}

pub fn unescape_cell(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut characters = value.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            out.push(character);
            continue;
        }
        match characters.next() {
            Some('\\') => out.push('\\'),
            Some('|') => out.push('|'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('s') => out.push(' '),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

pub fn encode_cell(value: Option<&str>) -> String {
    match value {
        None => EMPTY_CELL.to_string(),
        Some(text) => escape_cell(text),
    }
}

pub fn decode_cell(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed == EMPTY_CELL || trimmed == NONE_MARKER {
        return None;
    }
    Some(unescape_cell(trimmed))
}

pub fn split_row(line: &str) -> Vec<String> {
    let trimmed = line.trim();
    if !trimmed.starts_with('|') {
        return Vec::new();
    }
    let mut cells = Vec::new();
    let mut current = String::new();
    let mut ended_with_pipe = false;
    let mut characters = trimmed[1..].chars();
    while let Some(character) = characters.next() {
        if character == '\\' {
            current.push(character);
            if let Some(next) = characters.next() {
                current.push(next);
            }
            ended_with_pipe = false;
            continue;
        }
        if character == '|' {
            cells.push(current.trim().to_string());
            current = String::new();
            ended_with_pipe = true;
            continue;
        }
        current.push(character);
        ended_with_pipe = false;
    }
    if !ended_with_pipe {
        cells.push(current.trim().to_string());
    }
    cells
}

pub fn render_row(cells: &[String]) -> String {
    let mut out = String::from("|");
    for cell in cells {
        out.push(' ');
        out.push_str(cell);
        out.push_str(" |");
    }
    out
}

pub fn render_separator(columns: usize) -> String {
    let mut out = String::from("|");
    for _ in 0..columns {
        out.push_str(" --- |");
    }
    out
}

pub fn is_separator_row(line: &str) -> bool {
    let cells = split_row(line);
    !cells.is_empty()
        && cells.iter().all(|cell| {
            let trimmed = cell.trim_matches(':');
            !trimmed.is_empty() && trimmed.chars().all(|character| character == '-')
        })
}

pub fn render_field_line(key: &str, value: &str) -> String {
    format!("- {key}: {value}")
}

pub fn parse_field_line(line: &str) -> Option<(String, String)> {
    let trimmed = line.trim_start().trim_end_matches('\r');
    let body = trimmed.strip_prefix("- ")?;
    let (key, value) = body.split_once(": ")?;
    Some((key.trim().to_string(), value.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(value: &str) {
        let encoded = escape_cell(value);
        assert!(!encoded.contains('\n'), "{encoded}");
        assert!(!encoded.contains('\r'), "{encoded}");
        let row = render_row(&[encoded]);
        let cells = split_row(&row);
        assert_eq!(cells.len(), 1, "{row}");
        assert_eq!(decode_cell(&cells[0]).as_deref(), Some(value));
    }

    #[test]
    fn plain_and_unicode_values_round_trip() {
        round_trip("金额");
        round_trip("amount");
        round_trip("订单明细表");
        round_trip("a b c");
    }

    #[test]
    fn pipes_quotes_and_backslashes_round_trip() {
        round_trip("a|b");
        round_trip("a\\|b");
        round_trip("\\\\");
        round_trip("a\"b");
        round_trip("|");
        round_trip("\\");
    }

    #[test]
    fn newlines_tabs_and_boundary_spaces_round_trip() {
        round_trip("line1\nline2");
        round_trip("line1\r\nline2");
        round_trip("tab\there");
        round_trip(" leading");
        round_trip("trailing ");
        round_trip(" both ");
        round_trip("  ");
        round_trip("");
    }

    #[test]
    fn the_none_marker_survives_as_data() {
        assert_eq!(encode_cell(None), EMPTY_CELL);
        assert_eq!(decode_cell(EMPTY_CELL), None);
        assert_eq!(decode_cell(NONE_MARKER), None);
        assert_eq!(encode_cell(Some(NONE_MARKER)), "\\∅");
        assert_eq!(decode_cell("\\∅").as_deref(), Some(NONE_MARKER));
        assert_eq!(encode_cell(Some(EMPTY_CELL)), "\\—");
        assert_eq!(decode_cell("\\—").as_deref(), Some(EMPTY_CELL));
        round_trip(NONE_MARKER);
        round_trip(EMPTY_CELL);
    }

    #[test]
    fn empty_cells_show_a_clean_placeholder() {
        let rendered = encode_cell(None);
        assert_eq!(rendered, EMPTY_CELL);
        assert!(
            !rendered.contains('\u{2205}'),
            "empty cell must not leak the null marker: {rendered}"
        );
        assert!(
            !rendered.contains('\\'),
            "empty cell must not carry an escape backslash: {rendered}"
        );
        let row = render_row(&[encode_cell(None), encode_cell(Some("x"))]);
        assert!(
            !row.contains('\u{2205}'),
            "rendered row should not contain the null marker: {row}"
        );
    }

    #[test]
    fn rows_with_many_cells_split_on_unescaped_pipes_only() {
        let row = render_row(&[escape_cell("a|b"), escape_cell("c"), escape_cell("d|e|f")]);
        let cells = split_row(&row);
        assert_eq!(cells.len(), 3);
        assert_eq!(decode_cell(&cells[0]).as_deref(), Some("a|b"));
        assert_eq!(decode_cell(&cells[2]).as_deref(), Some("d|e|f"));
    }

    #[test]
    fn separator_rows_are_recognised() {
        assert!(is_separator_row("| --- | --- |"));
        assert!(is_separator_row("|:---|---:|"));
        assert!(!is_separator_row("| 1 | x |"));
        assert!(!is_separator_row("not a row"));
    }

    #[test]
    fn field_lines_carry_keys_and_raw_values() {
        let line = render_field_line("表注释", &escape_cell("a: b|c"));
        let (key, value) = parse_field_line(&line).unwrap();
        assert_eq!(key, "表注释");
        assert_eq!(decode_cell(&value).as_deref(), Some("a: b|c"));
        assert!(parse_field_line("plain text").is_none());
    }

    #[test]
    fn an_empty_field_line_value_is_still_parsed() {
        let line = render_field_line("表注释", "");
        let (key, value) = parse_field_line(&line).unwrap();
        assert_eq!(key, "表注释");
        assert_eq!(value, "");
        assert_eq!(decode_cell(&value).as_deref(), Some(""));
        let (key, value) = parse_field_line("- 表注释: \r").unwrap();
        assert_eq!(key, "表注释");
        assert_eq!(value, "");
    }

    #[test]
    fn non_table_lines_split_into_nothing() {
        assert!(split_row("# title").is_empty());
        assert!(split_row("").is_empty());
    }
}
