use dbcanon_types::changeset::DownstreamImpact;
use dbcanon_types::ExportLang;

use crate::policy::NotificationDigest;

pub const DETAIL_LIMIT: usize = 20;

pub struct MessageContext<'a> {
    pub project: &'a str,
    pub archive: &'a str,
    pub digest: NotificationDigest,
    pub details: &'a [String],
    pub downstream_impact: &'a [DownstreamImpact],
}

pub fn render(context: &MessageContext<'_>, lang: ExportLang) -> (String, String) {
    let digest = context.digest;
    let title = match lang {
        ExportLang::Zh => format!(
            "dbcanon 巡查 · {}：{} 个新问题 / {} 处结构变更",
            context.project, digest.new_issues, digest.structural_changes
        ),
        ExportLang::En => format!(
            "dbcanon patrol · {}: {} new issues / {} structural changes",
            context.project, digest.new_issues, digest.structural_changes
        ),
    };
    let mut body = String::new();
    match lang {
        ExportLang::Zh => {
            body.push_str(&format!("项目：{}\n", context.project));
            body.push_str(&format!(
                "问题：新增 {}，当前共 {}\n",
                digest.new_issues, digest.total_issues
            ));
            body.push_str(&format!("结构变更：{} 处\n", digest.structural_changes));
            body.push_str(&format!("留档：{}\n", context.archive));
        }
        ExportLang::En => {
            body.push_str(&format!("Project: {}\n", context.project));
            body.push_str(&format!(
                "Issues: {} new, {} in total\n",
                digest.new_issues, digest.total_issues
            ));
            body.push_str(&format!(
                "Structural changes: {}\n",
                digest.structural_changes
            ));
            body.push_str(&format!("Archive: {}\n", context.archive));
        }
    }
    if !context.details.is_empty() {
        body.push('\n');
        for detail in context.details.iter().take(DETAIL_LIMIT) {
            body.push_str(&format!("- {detail}\n"));
        }
        if context.details.len() > DETAIL_LIMIT {
            let hidden = context.details.len() - DETAIL_LIMIT;
            match lang {
                ExportLang::Zh => body.push_str(&format!("- 其余 {hidden} 条见留档\n")),
                ExportLang::En => {
                    body.push_str(&format!("- {hidden} more entries in the archive\n"))
                }
            }
        }
    }
    if !context.downstream_impact.is_empty() {
        body.push('\n');
        match lang {
            ExportLang::Zh => body.push_str(&format!(
                "下游影响清单（{} 个 DWS/ADS 表）：\n",
                context.downstream_impact.len()
            )),
            ExportLang::En => body.push_str(&format!(
                "Downstream impact ({} DWS/ADS tables):\n",
                context.downstream_impact.len()
            )),
        }
        for impact in context.downstream_impact.iter().take(DETAIL_LIMIT) {
            match lang {
                ExportLang::Zh => body.push_str(&format!(
                    "- {} -> {}（{}，{} 跳）\n",
                    impact.source_table, impact.affected_table, impact.layer, impact.hops
                )),
                ExportLang::En => body.push_str(&format!(
                    "- {} -> {} ({}, {} hops)\n",
                    impact.source_table, impact.affected_table, impact.layer, impact.hops
                )),
            }
        }
        if context.downstream_impact.len() > DETAIL_LIMIT {
            let hidden = context.downstream_impact.len() - DETAIL_LIMIT;
            match lang {
                ExportLang::Zh => body.push_str(&format!("- 其余 {hidden} 条下游影响见留档\n")),
                ExportLang::En => body.push_str(&format!(
                    "- {hidden} more downstream impacts in the archive\n"
                )),
            }
        }
    }
    body.push('\n');
    body.push_str(match lang {
        ExportLang::Zh => "这是一次只读巡查，没有改动项目文件。\n",
        ExportLang::En => "This patrol was read-only and changed no project files.\n",
    });
    (title, body)
}

pub fn render_test_message(lang: ExportLang) -> (String, String) {
    match lang {
        ExportLang::Zh => (
            "dbcanon 通知测试".to_string(),
            "如果你收到这条消息，说明本地通知通道已经可用。\n".to_string(),
        ),
        ExportLang::En => (
            "dbcanon notification test".to_string(),
            "If you received this message, the local notification channel works.\n".to_string(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_message_states_counts_archive_and_a_read_only_note() {
        let details = vec!["orders.amount added".to_string()];
        let digest = NotificationDigest {
            first_run: false,
            new_issues: 2,
            total_issues: 9,
            structural_changes: 1,
        };
        let (title, body) = render(
            &MessageContext {
                project: "demo",
                archive: "archives/20261211T141500Z",
                digest,
                details: &details,
                downstream_impact: &[],
            },
            ExportLang::Zh,
        );
        assert!(title.contains("2 个新问题"), "{title}");
        assert!(body.contains("当前共 9"), "{body}");
        assert!(body.contains("archives/20261211T141500Z"), "{body}");
        assert!(body.contains("- orders.amount added"), "{body}");
        assert!(body.contains("只读巡查"), "{body}");
    }

    #[test]
    fn long_detail_lists_are_trimmed() {
        let details: Vec<String> = (0..30).map(|index| format!("item {index}")).collect();
        let digest = NotificationDigest {
            first_run: false,
            new_issues: 30,
            total_issues: 30,
            structural_changes: 0,
        };
        let (_, body) = render(
            &MessageContext {
                project: "demo",
                archive: "archives/x",
                digest,
                details: &details,
                downstream_impact: &[],
            },
            ExportLang::En,
        );
        assert!(body.contains("item 19"), "{body}");
        assert!(!body.contains("item 20"), "{body}");
        assert!(body.contains("10 more entries"), "{body}");
    }
}
