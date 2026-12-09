const FORMULA_TRIGGER_BYTES: &[u8] = b"=+-@\t\r";
const EXCEL_SIGNIFICANT_DIGIT_LIMIT: usize = 15;

pub const UTF8_BOM: &str = "\u{feff}";
pub const LINE_ENDING: &str = "\r\n";

pub fn needs_formula_guard(value: &str) -> bool {
    let rest = value.trim_start_matches(' ');
    match rest.as_bytes().first() {
        Some(b'-') if is_excel_exact_decimal_literal(&rest[1..]) => false,
        Some(b'@') if !at_sign_begins_excel_formula(&rest[1..]) => false,
        Some(byte) if FORMULA_TRIGGER_BYTES.contains(byte) => true,
        _ => false,
    }
}

fn at_sign_begins_excel_formula(rest: &str) -> bool {
    rest.as_bytes().first().is_some_and(u8::is_ascii)
}

fn is_excel_exact_decimal_literal(value: &str) -> bool {
    let bytes = value.as_bytes();
    let digits = if matches!(bytes.first(), Some(b'+') | Some(b'-')) {
        &bytes[1..]
    } else {
        bytes
    };
    let valid_digits = |part: &[u8]| !part.is_empty() && part.iter().all(u8::is_ascii_digit);
    let valid = match digits.iter().position(|&byte| byte == b'.') {
        Some(dot) => valid_digits(&digits[..dot]) && valid_digits(&digits[dot + 1..]),
        None => valid_digits(digits),
    };
    valid
        && digits
            .iter()
            .filter(|&&byte| byte != b'.')
            .skip_while(|&&byte| byte == b'0')
            .count()
            <= EXCEL_SIGNIFICANT_DIGIT_LIMIT
}

pub fn push_formula_guard(out: &mut String, value: &str) {
    if needs_formula_guard(value) {
        out.push('\'');
    }
}

fn push_csv_escaped_content(out: &mut String, value: &str) {
    let mut rest = value;
    while let Some(position) = rest.find('"') {
        out.push_str(&rest[..=position]);
        out.push('"');
        rest = &rest[position + 1..];
    }
    out.push_str(rest);
}

pub fn push_csv_escaped(out: &mut String, value: &str) {
    out.push('"');
    push_csv_escaped_content(out, value);
    out.push('"');
}

pub fn push_csv_cell(out: &mut String, value: &str) {
    push_formula_guard(out, value);
    push_csv_escaped(out, value);
}

pub fn csv_row(cells: &[String]) -> String {
    let mut out = String::new();
    for (index, cell) in cells.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        push_csv_cell(&mut out, cell);
    }
    out.push_str(LINE_ENDING);
    out
}

pub fn render_csv(header: &[&str], rows: &[Vec<String>]) -> String {
    let mut out = String::from(UTF8_BOM);
    let header_cells: Vec<String> = header.iter().map(|value| value.to_string()).collect();
    out.push_str(&csv_row(&header_cells));
    for row in rows {
        out.push_str(&csv_row(row));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_and_separators_are_escaped() {
        let mut out = String::new();
        push_csv_cell(&mut out, "a\"b,c");
        assert_eq!(out, "\"a\"\"b,c\"");
    }

    #[test]
    fn newlines_stay_inside_one_cell() {
        let mut out = String::new();
        push_csv_cell(&mut out, "line1\nline2");
        assert_eq!(out, "\"line1\nline2\"");
    }

    #[test]
    fn formula_triggers_are_neutralised() {
        let mut out = String::new();
        push_csv_cell(&mut out, "=WEBSERVICE(\"x\")");
        assert_eq!(out, "'\"=WEBSERVICE(\"\"x\"\")\"");
        let mut guarded = String::new();
        push_csv_cell(&mut guarded, "@SUM(A1)");
        assert_eq!(guarded, "'\"@SUM(A1)\"");
        let mut spaced = String::new();
        push_csv_cell(&mut spaced, " =cmd");
        assert_eq!(spaced, "'\" =cmd\"");
    }

    #[test]
    fn plain_text_and_negative_decimals_are_left_alone() {
        assert!(!needs_formula_guard("金额"));
        assert!(!needs_formula_guard("-12.5"));
        assert!(!needs_formula_guard("-1"));
        assert!(needs_formula_guard("-2+1+cmd"));
        assert!(!needs_formula_guard("@冯十二"));
        assert!(needs_formula_guard("+8613800000000"));
    }

    #[test]
    fn long_negative_integers_keep_the_guard() {
        let value = format!("-{}", "9".repeat(20));
        assert!(needs_formula_guard(&value));
    }

    #[test]
    fn rendered_csv_starts_with_a_bom_and_uses_crlf() {
        let csv = render_csv(
            &["表名", "字段名"],
            &[
                vec!["orders".to_string(), "amount".to_string()],
                vec!["orders".to_string(), "note".to_string()],
            ],
        );
        assert!(csv.starts_with(UTF8_BOM));
        assert_eq!(csv.matches(LINE_ENDING).count(), 3);
        assert!(csv.contains("\"orders\",\"amount\""));
    }

    #[test]
    fn empty_rows_still_produce_a_header() {
        let csv = render_csv(&["a"], &[]);
        assert_eq!(csv, format!("{UTF8_BOM}\"a\"\r\n"));
    }
}
