use std::collections::BTreeSet;

const ASCII_STOPWORDS: [&str; 26] = [
    "the", "and", "for", "are", "was", "were", "with", "this", "that", "from", "not", "you", "is",
    "of", "to", "in", "it", "as", "by", "or", "on", "at", "be", "an", "if", "we",
];

/// True for a CJK ideograph that carries meaning on its own (unigram and bigram indexing).
pub fn is_cjk_char(value: char) -> bool {
    matches!(value as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF)
}

/// Splits text into index tokens: CJK unigrams plus adjacent bigrams, lowercase ASCII words.
pub fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = BTreeSet::new();
    let chars: Vec<char> = text.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        let current = chars[index];
        if is_cjk_char(current) {
            let start = index;
            while index < chars.len() && is_cjk_char(chars[index]) {
                index += 1;
            }
            let run = &chars[start..index];
            for value in run {
                tokens.insert(value.to_string());
            }
            for window in run.windows(2) {
                tokens.insert(window.iter().collect());
            }
        } else if current.is_ascii_alphanumeric() {
            let start = index;
            while index < chars.len() && chars[index].is_ascii_alphanumeric() {
                index += 1;
            }
            let word: String = chars[start..index]
                .iter()
                .collect::<String>()
                .to_ascii_lowercase();
            if word.len() >= 2 && !ASCII_STOPWORDS.contains(&word.as_str()) {
                tokens.insert(word);
            }
        } else {
            index += 1;
        }
    }
    tokens.into_iter().collect()
}

/// Relative importance of a query token: ASCII words and CJK bigrams beat single characters.
pub fn token_weight(token: &str) -> u32 {
    let chars: Vec<char> = token.chars().collect();
    match chars.as_slice() {
        [only] if is_cjk_char(*only) => 1,
        [first, second] if is_cjk_char(*first) && is_cjk_char(*second) => 2,
        _ => 3,
    }
}

/// Character index of the first case-insensitive occurrence of the token.
pub fn find_token(body: &str, token: &str) -> Option<usize> {
    let haystack: Vec<char> = body.chars().collect();
    let needle: Vec<char> = token.chars().collect();
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    let lowered: Vec<char> = haystack
        .iter()
        .map(|value| value.to_ascii_lowercase())
        .collect();
    (0..=haystack.len() - needle.len())
        .find(|start| (0..needle.len()).all(|offset| lowered[start + offset] == needle[offset]))
}

/// Short excerpt around a character position with collapsed whitespace.
pub fn snippet_around(body: &str, center: usize, radius: usize) -> String {
    let chars: Vec<char> = body.chars().collect();
    let start = center.saturating_sub(radius);
    let end = (center + radius).min(chars.len());
    let text: String = chars[start..end].iter().collect();
    let collapsed = text.split_whitespace().collect::<Vec<&str>>().join(" ");
    let mut snippet = collapsed.trim().to_string();
    if start > 0 {
        snippet.insert(0, '…');
    }
    if end < chars.len() {
        snippet.push('…');
    }
    snippet
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chinese_text_yields_characters_and_bigrams() {
        let tokens = tokenize("会员编码");
        assert!(tokens.contains(&"会".to_string()));
        assert!(tokens.contains(&"会员".to_string()));
        assert!(tokens.contains(&"员编".to_string()));
        assert!(tokens.contains(&"编码".to_string()));
        assert!(!tokens.contains(&"会员编码".to_string()));
    }

    #[test]
    fn english_words_lowercase_and_drop_single_letters_and_stopwords() {
        let tokens = tokenize("The BSEG MANDT is a Client field");
        assert!(tokens.contains(&"bseg".to_string()));
        assert!(tokens.contains(&"mandt".to_string()));
        assert!(tokens.contains(&"client".to_string()));
        assert!(!tokens.contains(&"the".to_string()));
        assert!(!tokens.contains(&"a".to_string()));
        assert!(!tokens.contains(&"is".to_string()));
    }

    #[test]
    fn punctuation_separates_words_and_keeps_identifiers_apart() {
        let tokens = tokenize("bseg.mandt, vbrk-vbeln (主键)");
        for expected in ["bseg", "mandt", "vbrk", "vbeln", "主键"] {
            assert!(tokens.contains(&expected.to_string()), "{tokens:?}");
        }
    }

    #[test]
    fn tokens_are_sorted_and_unique() {
        let tokens = tokenize("会员 会员 会员编码");
        let mut sorted = tokens.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(tokens, sorted);
    }

    #[test]
    fn weights_favour_words_and_bigrams_over_single_characters() {
        assert_eq!(token_weight("会"), 1);
        assert_eq!(token_weight("会员"), 2);
        assert_eq!(token_weight("mandt"), 3);
    }

    #[test]
    fn find_token_is_case_insensitive_and_char_safe() {
        let body = "会员编码 MEMBER_CODE 是会员唯一标识";
        assert_eq!(find_token(body, "会员编码"), Some(0));
        assert_eq!(find_token(body, "member_code"), Some(5));
        assert_eq!(find_token(body, "不存在"), None);
    }

    #[test]
    fn snippets_are_trimmed_with_ellipsis_markers() {
        let body = "开头".to_string() + &"填充".repeat(60) + "会员编码" + &"尾巴".repeat(60);
        let center = find_token(&body, "会员编码").unwrap();
        let snippet = snippet_around(&body, center, 10);
        assert!(snippet.contains("会员编码"), "{snippet}");
        assert!(snippet.starts_with('…'), "{snippet}");
        assert!(snippet.ends_with('…'), "{snippet}");
        assert!(!snippet.contains('\n'));
    }
}
