use dbcanon_types::{DbCanonError, SqlDocument};
use serde::{Deserialize, Serialize};
use sqlparser::tokenizer::{Token, Tokenizer};

use crate::dialect::SqlDialect;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatementSpan {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentifierUse {
    pub value: String,
    pub chain: Vec<String>,
    pub previous_word: Option<String>,
    pub line: usize,
    pub trailing_period: bool,
}

pub fn statement_spans(text: &str) -> Vec<StatementSpan> {
    let bytes = text.as_bytes();
    let mut spans = Vec::new();
    let mut start = 0;
    let mut index = 0;
    let mut depth: usize = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\'' | b'"' | b'`' => {
                index = skip_quoted(bytes, index, bytes[index]);
            }
            b'-' if bytes.get(index + 1) == Some(&b'-') => {
                while index < bytes.len() && bytes[index] != b'\n' {
                    index += 1;
                }
            }
            b'/' if bytes.get(index + 1) == Some(&b'*') => {
                index += 2;
                while index < bytes.len()
                    && !(bytes[index] == b'*' && bytes.get(index + 1) == Some(&b'/'))
                {
                    index += 1;
                }
                index = (index + 2).min(bytes.len());
            }
            b'(' => {
                depth += 1;
                index += 1;
            }
            b')' => {
                depth = depth.saturating_sub(1);
                index += 1;
            }
            b';' if depth == 0 => {
                push_span(&mut spans, text, start, index);
                index += 1;
                start = index;
            }
            _ => index += 1,
        }
    }
    push_span(&mut spans, text, start, bytes.len());
    spans
}

fn push_span(spans: &mut Vec<StatementSpan>, text: &str, start: usize, end: usize) {
    if start > end || !text[start..end].trim().is_empty() {
        spans.push(StatementSpan { start, end });
    }
}

fn skip_quoted(bytes: &[u8], start: usize, quote: u8) -> usize {
    let mut index = start + 1;
    while index < bytes.len() {
        if bytes[index] == b'\\' {
            index += 2;
            continue;
        }
        if bytes[index] == quote {
            if bytes.get(index + 1) == Some(&quote) {
                index += 2;
                continue;
            }
            return index + 1;
        }
        index += 1;
    }
    bytes.len()
}

pub fn identifier_uses(sql: &str, dialect: SqlDialect) -> Result<Vec<IdentifierUse>, DbCanonError> {
    let parser_dialect = dialect.parser_dialect();
    let tokens = Tokenizer::new(parser_dialect.as_ref(), sql)
        .tokenize_with_location()
        .map_err(|error| DbCanonError::Parse(error.to_string()))?;
    let tokens: Vec<_> = tokens
        .into_iter()
        .filter(|token| !matches!(token.token, Token::Whitespace(_)))
        .collect();
    let names: Vec<Option<String>> = tokens
        .iter()
        .map(|token| match &token.token {
            Token::Word(word) => Some(word.value.clone()),
            _ => None,
        })
        .collect();
    let mut uses = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        let Some(value) = names[index].clone() else {
            continue;
        };
        let mut chain = Vec::new();
        let mut cursor = index;
        while cursor >= 2 && tokens[cursor - 1].token == Token::Period {
            let Some(prefix) = names[cursor - 2].clone() else {
                break;
            };
            chain.insert(0, prefix);
            cursor -= 2;
        }
        chain.push(value);
        let previous_word = names[..cursor]
            .iter()
            .rev()
            .find_map(|name| name.as_ref())
            .map(|name| name.to_ascii_lowercase());
        uses.push(IdentifierUse {
            value: names[index].clone().unwrap_or_default(),
            chain,
            previous_word,
            line: token.span.start.line as usize,
            trailing_period: tokens
                .get(index + 1)
                .is_some_and(|next| next.token == Token::Period),
        });
    }
    Ok(uses)
}

pub fn document_uses(document: &SqlDocument) -> Result<Vec<Vec<IdentifierUse>>, DbCanonError> {
    let dialect = SqlDialect::from_name(&document.dialect)
        .map_err(|reason| DbCanonError::InvalidInput(reason))?;
    statement_spans(&document.text)
        .into_iter()
        .filter(|span| !document.text[span.start..span.end].trim().is_empty())
        .map(|span| {
            let text = &document.text[span.start..span.end];
            let leading = text.len() - text.trim_start().len();
            let base = 1 + text[..leading].matches('\n').count();
            let mut uses = identifier_uses(text, dialect)?;
            for entry in &mut uses {
                entry.line += base - 1;
            }
            Ok(uses)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialect::SqlDialect;

    fn use_of<'a>(uses: &'a [IdentifierUse], value: &str) -> &'a IdentifierUse {
        uses.iter()
            .find(|entry| entry.value == value)
            .unwrap_or_else(|| panic!("missing {value} in {uses:?}"))
    }

    #[test]
    fn statement_spans_split_on_top_level_semicolons_only() {
        let text = "SELECT a FROM t; SELECT ';' , b\nFROM u; SELECT 1";
        let spans = statement_spans(text);
        assert_eq!(spans.len(), 3);
        assert_eq!(&text[spans[0].start..spans[0].end], "SELECT a FROM t");
        assert_eq!(&text[spans[2].start..spans[2].end], " SELECT 1");
    }

    #[test]
    fn statement_spans_ignore_semicolons_in_comments_and_parens() {
        let text = "SELECT (1;2) FROM t; -- ; ignored\nSELECT 3 /* ; */ FROM u;";
        let spans = statement_spans(text);
        assert_eq!(spans.len(), 2);
        assert!(&text[spans[1].start..spans[1].end].contains("SELECT 3"));
    }

    #[test]
    fn identifier_uses_report_line_chain_and_previous_word() {
        let sql = "SELECT t.amount\nFROM internal.dw_pro.orders t\nJOIN `dim_shop` s ON s.shop_id = t.shop_id";
        let uses = identifier_uses(sql, SqlDialect::Doris).unwrap();
        let table = use_of(&uses, "orders");
        assert_eq!(table.chain, vec!["internal", "dw_pro", "orders"]);
        assert_eq!(table.previous_word.as_deref(), Some("from"));
        assert_eq!(table.line, 2);
        let quoted = use_of(&uses, "dim_shop");
        assert_eq!(quoted.previous_word.as_deref(), Some("join"));
        let column = use_of(&uses, "amount");
        assert_eq!(column.chain, vec!["t", "amount"]);
        assert_eq!(column.previous_word.as_deref(), Some("select"));
        let alias = uses
            .iter()
            .find(|entry| entry.value == "t" && entry.previous_word.as_deref() == Some("orders"))
            .unwrap();
        assert_eq!(alias.previous_word.as_deref(), Some("orders"));
        assert_eq!(use_of(&uses, "shop_id").line, 3);
    }

    #[test]
    fn identifier_uses_are_grouped_per_statement() {
        let document = SqlDocument {
            source_kind: dbcanon_types::SourceKind::SqlFile,
            source_name: "report".to_string(),
            relative_path: None,
            dialect: "mysql".to_string(),
            text: "SELECT 1 FROM a;\nSELECT 2
FROM b;"
                .to_string(),
        };
        let grouped = document_uses(&document).unwrap();
        assert_eq!(grouped.len(), 2);
        assert!(grouped[0].iter().any(|entry| entry.value == "a"));
        assert!(!grouped[0].iter().any(|entry| entry.value == "b"));
        assert_eq!(
            grouped[1]
                .iter()
                .find(|entry| entry.value == "b")
                .map(|entry| entry.line),
            Some(2)
        );
    }

    #[test]
    fn unknown_dialect_is_rejected() {
        let document = SqlDocument {
            source_kind: dbcanon_types::SourceKind::SqlFile,
            source_name: "report".to_string(),
            relative_path: None,
            dialect: "nope".to_string(),
            text: "SELECT 1".to_string(),
        };
        assert!(document_uses(&document).is_err());
    }
}
