pub fn strip_code_fence(content: &str) -> &str {
    let trimmed = content.trim();
    let Some(start) = trimmed.find("```") else {
        return trimmed;
    };
    let after = &trimmed[start + 3..];
    let after = match after.find('\n') {
        Some(index) => &after[index + 1..],
        None => after,
    };
    match after.find("```") {
        Some(end) => after[..end].trim(),
        None => after.trim(),
    }
}

pub fn extract_json_object(content: &str) -> Option<&str> {
    let text = strip_code_fence(content);
    let bytes = text.as_bytes();
    let start = text.find('{')?;
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for index in start..bytes.len() {
        let byte = bytes[index];
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&text[start..=index]);
                }
            }
            _ => {}
        }
    }
    None
}

pub fn clamp_confidence(value: Option<f64>) -> Option<f32> {
    value.map(|value| {
        if value.is_nan() {
            return 0.0;
        }
        value.clamp(0.0, 1.0) as f32
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_plain_json_object() {
        assert_eq!(
            extract_json_object(r#"前言 {"a":1} 后缀"#),
            Some(r#"{"a":1}"#)
        );
    }

    #[test]
    fn extracts_fenced_json() {
        let content = "这是解释：\n```json\n{\"a\": {\"b\": 2}}\n```\n完毕";
        assert_eq!(extract_json_object(content), Some(r#"{"a": {"b": 2}}"#));
    }

    #[test]
    fn ignores_braces_inside_strings() {
        let content = r#"{"text":"包含 } 与 { 的文本","ok":true}"#;
        assert_eq!(extract_json_object(content), Some(content));
    }

    #[test]
    fn handles_escaped_quotes() {
        let content = r#"{"text":"引号 \" 中间","ok":true}"#;
        assert_eq!(extract_json_object(content), Some(content));
    }

    #[test]
    fn returns_none_without_object() {
        assert_eq!(extract_json_object("没有 JSON"), None);
        assert_eq!(extract_json_object("{未闭合"), None);
    }

    #[test]
    fn clamps_confidence_between_zero_and_one() {
        assert_eq!(clamp_confidence(Some(1.7)), Some(1.0));
        assert_eq!(clamp_confidence(Some(-0.2)), Some(0.0));
        assert_eq!(clamp_confidence(Some(f64::NAN)), Some(0.0));
        assert_eq!(clamp_confidence(None), None);
    }
}
