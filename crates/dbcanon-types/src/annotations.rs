use serde::{Deserialize, Serialize};

pub const COMMENT_SOURCE_DB: &str = "source_db";
pub const COMMENT_SOURCE_HUMAN: &str = "human";
pub const COMMENT_SOURCE_AI: &str = "ai";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnnotationSource {
    SourceDb,
    Human,
    Ai,
}

impl AnnotationSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SourceDb => COMMENT_SOURCE_DB,
            Self::Human => COMMENT_SOURCE_HUMAN,
            Self::Ai => COMMENT_SOURCE_AI,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::SourceDb => "源库",
            Self::Human => "人工",
            Self::Ai => "AI建议",
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        match label.trim() {
            "源库" => Some(Self::SourceDb),
            "人工" => Some(Self::Human),
            "AI建议" => Some(Self::Ai),
            _ => None,
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code.trim() {
            COMMENT_SOURCE_DB => Some(Self::SourceDb),
            COMMENT_SOURCE_HUMAN => Some(Self::Human),
            COMMENT_SOURCE_AI => Some(Self::Ai),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnnotationEntry {
    pub table: String,
    #[serde(default)]
    pub column: Option<String>,
    #[serde(default)]
    pub comment: Option<String>,
    pub source: AnnotationSource,
    #[serde(default)]
    pub confidence: Option<f32>,
    #[serde(default)]
    pub confirmed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_by: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedComment {
    pub comment: Option<String>,
    pub source: Option<AnnotationSource>,
    pub confidence: Option<f32>,
    pub confirmed: bool,
}

impl ResolvedComment {
    pub fn empty() -> Self {
        Self {
            comment: None,
            source: None,
            confidence: None,
            confirmed: false,
        }
    }

    pub fn has_comment(&self) -> bool {
        self.comment
            .as_deref()
            .map(|value| !value.trim().is_empty())
            .unwrap_or(false)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnnotationReportRow {
    pub table: String,
    pub column: Option<String>,
    pub comment: Option<String>,
    pub source: Option<String>,
    pub source_label: Option<String>,
    pub confidence: Option<f32>,
    pub confirmed: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_labels_round_trip_through_chinese() {
        for source in [
            AnnotationSource::SourceDb,
            AnnotationSource::Human,
            AnnotationSource::Ai,
        ] {
            assert_eq!(
                AnnotationSource::from_label(source.label_zh()),
                Some(source)
            );
            assert_eq!(AnnotationSource::from_code(source.as_str()), Some(source));
        }
        assert_eq!(AnnotationSource::from_label("unknown"), None);
    }

    #[test]
    fn resolved_comment_treats_blank_as_missing() {
        let blank = ResolvedComment {
            comment: Some("   ".to_string()),
            source: Some(AnnotationSource::Ai),
            confidence: Some(0.4),
            confirmed: false,
        };
        assert!(!blank.has_comment());
        assert!(!ResolvedComment::empty().has_comment());
    }

    #[test]
    fn annotation_entry_round_trips_through_json() {
        let entry = AnnotationEntry {
            table: "orders".to_string(),
            column: Some("amount".to_string()),
            comment: Some("金额".to_string()),
            source: AnnotationSource::Ai,
            confidence: Some(0.62),
            confirmed: false,
            updated_at: None,
            updated_by: None,
        };
        let text = serde_json::to_string(&entry).unwrap();
        let parsed: AnnotationEntry = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed, entry);
    }
}
