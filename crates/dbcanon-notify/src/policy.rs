use dbcanon_types::ExportLang;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct NotificationDigest {
    #[serde(default)]
    pub first_run: bool,
    #[serde(default)]
    pub new_issues: usize,
    #[serde(default)]
    pub total_issues: usize,
    #[serde(default)]
    pub structural_changes: usize,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriggerPolicy {
    #[serde(default = "yes")]
    pub send_on_new_issues: bool,
    #[serde(default = "yes")]
    pub send_on_structural_changes: bool,
    #[serde(default)]
    pub send_on_first_run: bool,
}

impl Default for TriggerPolicy {
    fn default() -> Self {
        Self {
            send_on_new_issues: yes(),
            send_on_structural_changes: yes(),
            send_on_first_run: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TriggerDecision {
    Send { reason: String },
    Skip { reason: String },
}

impl TriggerDecision {
    pub fn is_send(&self) -> bool {
        matches!(self, Self::Send { .. })
    }

    pub fn reason(&self) -> &str {
        match self {
            Self::Send { reason } | Self::Skip { reason } => reason,
        }
    }
}

impl TriggerPolicy {
    pub fn decide(&self, digest: &NotificationDigest, lang: ExportLang) -> TriggerDecision {
        if digest.first_run && !self.send_on_first_run {
            return TriggerDecision::Skip {
                reason: match lang {
                    ExportLang::Zh => "首期基线不推送".to_string(),
                    ExportLang::En => "first baseline is archived without notifying".to_string(),
                },
            };
        }
        let mut reasons: Vec<String> = Vec::new();
        if digest.new_issues > 0 && self.send_on_new_issues {
            reasons.push(match lang {
                ExportLang::Zh => format!("发现 {} 个新问题", digest.new_issues),
                ExportLang::En => format!("{} new issues", digest.new_issues),
            });
        }
        if digest.structural_changes > 0 && self.send_on_structural_changes {
            reasons.push(match lang {
                ExportLang::Zh => format!("{} 处结构变更", digest.structural_changes),
                ExportLang::En => format!("{} structural changes", digest.structural_changes),
            });
        }
        if reasons.is_empty() {
            return TriggerDecision::Skip {
                reason: match lang {
                    ExportLang::Zh => "没有新问题或结构变更".to_string(),
                    ExportLang::En => "no new issues and no structural changes".to_string(),
                },
            };
        }
        TriggerDecision::Send {
            reason: reasons.join(" / "),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest(new_issues: usize, structural_changes: usize) -> NotificationDigest {
        NotificationDigest {
            first_run: false,
            new_issues,
            total_issues: 12,
            structural_changes,
        }
    }

    #[test]
    fn default_policy_pushes_only_on_new_work() {
        let policy = TriggerPolicy::default();
        assert!(!policy.decide(&digest(0, 0), ExportLang::Zh).is_send());
        assert!(policy.decide(&digest(1, 0), ExportLang::Zh).is_send());
        assert!(policy.decide(&digest(0, 1), ExportLang::Zh).is_send());
        assert!(policy.decide(&digest(3, 2), ExportLang::Zh).is_send());
        assert_eq!(
            policy.decide(&digest(3, 2), ExportLang::Zh).reason(),
            "发现 3 个新问题 / 2 处结构变更"
        );
    }

    #[test]
    fn the_first_baseline_is_silent_unless_explicitly_allowed() {
        let first = NotificationDigest {
            first_run: true,
            ..digest(0, 0)
        };
        assert!(!TriggerPolicy::default()
            .decide(&first, ExportLang::Zh)
            .is_send());
        let policy = TriggerPolicy {
            send_on_first_run: true,
            ..TriggerPolicy::default()
        };
        assert!(!policy.decide(&first, ExportLang::Zh).is_send());
        let with_new_issues = NotificationDigest {
            new_issues: 5,
            ..first
        };
        assert!(policy.decide(&with_new_issues, ExportLang::Zh).is_send());
    }

    #[test]
    fn individual_triggers_can_be_disabled() {
        let policy = TriggerPolicy {
            send_on_structural_changes: false,
            ..TriggerPolicy::default()
        };
        assert!(!policy.decide(&digest(0, 9), ExportLang::En).is_send());
        assert!(policy.decide(&digest(2, 9), ExportLang::En).is_send());
        assert_eq!(
            policy.decide(&digest(2, 9), ExportLang::En).reason(),
            "2 new issues"
        );
    }
}
