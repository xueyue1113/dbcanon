use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::DbCanonError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportLang {
    #[default]
    En,
    Zh,
}

impl ExportLang {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Zh => "zh",
        }
    }

    pub fn parse(value: &str) -> Result<Self, DbCanonError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "en" | "english" => Ok(Self::En),
            "zh" | "zh-cn" | "cn" | "chinese" => Ok(Self::Zh),
            other => Err(DbCanonError::InvalidInput(format!(
                "unsupported export language: {other}; expected en or zh"
            ))),
        }
    }
}

impl FromStr for ExportLang {
    type Err = DbCanonError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

impl fmt::Display for ExportLang {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentTarget {
    Claude,
    Cursor,
    Agents,
}

impl AgentTarget {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Cursor => "cursor",
            Self::Agents => "agents",
        }
    }

    pub fn parse(value: &str) -> Result<Self, DbCanonError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "claude" | "claude-code" => Ok(Self::Claude),
            "cursor" => Ok(Self::Cursor),
            "agents" | "codex" | "windsurf" | "antigravity" => Ok(Self::Agents),
            other => Err(DbCanonError::InvalidInput(format!(
                "unsupported agent target: {other}; expected one of claude, cursor, agents"
            ))),
        }
    }

    pub fn parse_list(csv: &str) -> Result<Vec<Self>, DbCanonError> {
        let trimmed = csv.trim();
        if trimmed.is_empty() {
            return Err(DbCanonError::InvalidInput(
                "agent target list must not be empty; expected one or more of claude, cursor, agents"
                    .to_string(),
            ));
        }
        let mut out = Vec::new();
        for token in trimmed.split(',') {
            let token = token.trim();
            if token.is_empty() {
                return Err(DbCanonError::InvalidInput(
                    "agent target list contains an empty entry; expected one or more of claude, cursor, agents"
                        .to_string(),
                ));
            }
            let target = Self::parse(token)?;
            if !out.contains(&target) {
                out.push(target);
            }
        }
        Ok(out)
    }
}

impl FromStr for AgentTarget {
    type Err = DbCanonError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

impl fmt::Display for AgentTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_lang_defaults_to_english_and_parses_aliases() {
        assert_eq!(ExportLang::default(), ExportLang::En);
        assert_eq!(ExportLang::parse("EN").unwrap(), ExportLang::En);
        assert_eq!(ExportLang::parse("english").unwrap(), ExportLang::En);
        assert_eq!(ExportLang::parse("zh-CN").unwrap(), ExportLang::Zh);
        assert_eq!(ExportLang::parse("chinese").unwrap(), ExportLang::Zh);
        assert!(ExportLang::parse("fr").is_err());
    }

    #[test]
    fn agent_target_parses_aliases_and_deduplicates_lists() {
        assert_eq!(
            AgentTarget::parse_list("claude-code, cursor, codex, claude, windsurf, antigravity")
                .unwrap(),
            vec![
                AgentTarget::Claude,
                AgentTarget::Cursor,
                AgentTarget::Agents
            ]
        );
        assert!(AgentTarget::parse_list("").is_err());
        assert!(AgentTarget::parse_list("claude,,cursor").is_err());
        assert!(AgentTarget::parse_list("claude,unknown").is_err());
    }
}
