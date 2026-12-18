use serde::{Deserialize, Serialize};

use crate::chat::{ChatMessage, ChatRequest, Model, ModelError};
use crate::parse::{clamp_confidence, extract_json_object};

pub const MAX_LINEAGE_FILES: usize = 12;
pub const MAX_LINEAGE_FILE_CHARS: usize = 24_000;
pub const MAX_LINEAGE_TOTAL_CHARS: usize = 80_000;
pub const MAX_LINEAGE_EDGES: usize = 300;

pub const LINEAGE_SYSTEM_PROMPT: &str = "你是数据库血缘分析助手。用户会提供若干 SQL、存储过程、ETL 脚本或数据说明文件。请只依据这些文件内容，推断表级与字段级数据血缘关系。只输出一个 JSON 对象，不要输出 Markdown 代码块或任何额外解释。严格使用以下结构：{\"summary\":\"一段中文总体结论\",\"nodes\":[{\"name\":\"表名或库.表\",\"role\":\"source|target|intermediate\",\"note\":\"简短说明\"}],\"edges\":[{\"source\":\"来源表或来源字段\",\"target\":\"目标表或目标字段\",\"relation\":\"insert_select|join|update|derive|lookup|other\",\"evidence\":\"文件中的关键片段或行号\",\"confidence\":0.8,\"note\":\"简短说明\"}],\"warnings\":[\"不确定或缺失信息\"]}。要求：source 与 target 使用统一写法，字段级用 表.字段，表级直接写 表名；relation 只使用给定枚举之一；confidence 为 0 到 1 的小数；evidence 必须是文件中出现的真实内容或行号，不要编造；文件里没有依据的关系不要输出，信息不足时写入 warnings；没有识别到关系时 edges 返回空数组。";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LineageFile {
    pub name: String,
    pub content: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LineageFileInfo {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub chars: usize,
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LineageEdge {
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub relation: String,
    #[serde(default)]
    pub evidence: String,
    #[serde(default)]
    pub confidence: Option<f32>,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LineageNode {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LineageAnalysis {
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub edges: Vec<LineageEdge>,
    #[serde(default)]
    pub nodes: Vec<LineageNode>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub files: Vec<LineageFileInfo>,
    #[serde(default)]
    pub truncated: bool,
}

fn prepared_files(files: &[LineageFile]) -> (Vec<LineageFile>, Vec<LineageFileInfo>, bool) {
    let mut prepared = Vec::new();
    let mut infos = Vec::new();
    let mut total = 0usize;
    let mut truncated = false;
    for file in files {
        if prepared.len() >= MAX_LINEAGE_FILES {
            truncated = true;
            break;
        }
        let content = file.content.trim();
        if content.is_empty() {
            continue;
        }
        let name = file.name.trim();
        let name = if name.is_empty() {
            "未命名文件"
        } else {
            name
        };
        let mut chars: Vec<char> = content.chars().collect();
        let original_chars = chars.len();
        let mut file_truncated = false;
        if chars.len() > MAX_LINEAGE_FILE_CHARS {
            chars.truncate(MAX_LINEAGE_FILE_CHARS);
            file_truncated = true;
        }
        if total + chars.len() > MAX_LINEAGE_TOTAL_CHARS {
            let remaining = MAX_LINEAGE_TOTAL_CHARS.saturating_sub(total);
            if remaining == 0 {
                truncated = true;
                break;
            }
            chars.truncate(remaining);
            file_truncated = true;
        }
        total += chars.len();
        if file_truncated {
            truncated = true;
        }
        let mut text: String = chars.into_iter().collect();
        if file_truncated {
            text.push_str("\n...[内容过长，已截断]");
        }
        infos.push(LineageFileInfo {
            name: name.to_string(),
            chars: original_chars,
            truncated: file_truncated,
        });
        prepared.push(LineageFile {
            name: name.to_string(),
            content: text,
        });
    }
    (prepared, infos, truncated)
}

pub fn build_lineage_request(files: &[LineageFile]) -> (ChatRequest, Vec<LineageFileInfo>, bool) {
    let (prepared, infos, truncated) = prepared_files(files);
    let mut user = String::from("请分析以下文件中的数据血缘关系，并只输出符合约定的 JSON 对象：\n");
    for file in &prepared {
        user.push_str(&format!(
            "\n===== 文件: {} =====\n{}\n",
            file.name, file.content
        ));
    }
    let request = ChatRequest::new(vec![
        ChatMessage::system(LINEAGE_SYSTEM_PROMPT),
        ChatMessage::user(user),
    ]);
    (request, infos, truncated)
}

fn response_preview(content: &str) -> String {
    let text: String = content.trim().chars().take(160).collect();
    if text.is_empty() {
        "（空响应）".to_string()
    } else {
        text
    }
}

pub fn parse_lineage_response(
    content: &str,
    files: Vec<LineageFileInfo>,
    truncated: bool,
) -> Result<LineageAnalysis, ModelError> {
    let json = extract_json_object(content).ok_or_else(|| {
        ModelError::Response(format!(
            "模型没有返回 JSON 对象：{}",
            response_preview(content)
        ))
    })?;
    let mut analysis: LineageAnalysis = serde_json::from_str(json)
        .map_err(|error| ModelError::Response(format!("血缘 JSON 解析失败：{error}")))?;
    analysis.summary = analysis.summary.trim().to_string();
    let mut edges = Vec::new();
    for mut edge in std::mem::take(&mut analysis.edges) {
        edge.source = edge.source.trim().to_string();
        edge.target = edge.target.trim().to_string();
        if edge.source.is_empty() && edge.target.is_empty() {
            continue;
        }
        edge.relation = edge.relation.trim().to_string();
        edge.evidence = edge.evidence.trim().to_string();
        edge.note = edge.note.trim().to_string();
        edge.confidence = clamp_confidence(edge.confidence.map(f64::from));
        edges.push(edge);
        if edges.len() >= MAX_LINEAGE_EDGES {
            analysis
                .warnings
                .push(format!("血缘关系超过 {MAX_LINEAGE_EDGES} 条，已截断"));
            break;
        }
    }
    analysis.edges = edges;
    analysis.nodes.retain_mut(|node| {
        node.name = node.name.trim().to_string();
        node.role = node.role.trim().to_string();
        node.note = node.note.trim().to_string();
        !node.name.is_empty()
    });
    analysis.warnings = analysis
        .warnings
        .into_iter()
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
        .collect();
    analysis.files = files;
    analysis.truncated = truncated;
    if analysis.summary.is_empty() && analysis.edges.is_empty() {
        analysis.summary = "AI 未返回摘要，也未识别出血缘关系。".to_string();
    }
    Ok(analysis)
}

pub async fn analyze_lineage(
    model: &dyn Model,
    files: &[LineageFile],
) -> Result<LineageAnalysis, ModelError> {
    let (request, infos, truncated) = build_lineage_request(files);
    if infos.is_empty() {
        return Err(ModelError::Rejected(
            "请先提供至少一个包含内容的文件".to_string(),
        ));
    }
    let response = model.complete(&request).await?;
    parse_lineage_response(&response.content, infos, truncated)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::testing::ScriptedModel;

    #[test]
    fn request_embeds_files_and_json_rules() {
        let files = vec![LineageFile {
            name: "etl.sql".to_string(),
            content: "insert into dwd_orders select * from ods_orders;".to_string(),
        }];
        let (request, infos, truncated) = build_lineage_request(&files);
        assert_eq!(request.messages.len(), 2);
        assert!(request.messages[0].content.contains("\"edges\""));
        assert!(request.messages[1].content.contains("etl.sql"));
        assert!(request.messages[1].content.contains("dwd_orders"));
        assert_eq!(infos.len(), 1);
        assert_eq!(infos[0].chars, 48);
        assert!(!truncated);
    }

    #[test]
    fn oversized_and_extra_files_are_trimmed() {
        let mut files: Vec<LineageFile> = (0..20)
            .map(|index| LineageFile {
                name: format!("f{index}.sql"),
                content: "select 1;".to_string(),
            })
            .collect();
        files.push(LineageFile {
            name: "empty.sql".to_string(),
            content: "   ".to_string(),
        });
        let (_, infos, truncated) = build_lineage_request(&files);
        assert_eq!(infos.len(), MAX_LINEAGE_FILES);
        assert!(truncated);

        let big = vec![LineageFile {
            name: "big.sql".to_string(),
            content: "a".repeat(MAX_LINEAGE_FILE_CHARS + 100),
        }];
        let (request, infos, truncated) = build_lineage_request(&big);
        assert!(truncated);
        assert!(infos[0].truncated);
        assert_eq!(infos[0].chars, MAX_LINEAGE_FILE_CHARS + 100);
        assert!(request.messages[1].content.contains("已截断"));
    }

    #[tokio::test]
    async fn parses_fenced_lineage_json_and_clamps_confidence() {
        let reply = "分析结果：\n```json\n{\"summary\":\"orders 来自 ods_orders\",\"nodes\":[{\"name\":\"ods_orders\",\"role\":\"source\",\"note\":\"源表\"}],\"edges\":[{\"source\":\"ods_orders\",\"target\":\"dwd_orders\",\"relation\":\"insert_select\",\"evidence\":\"insert into dwd_orders\",\"confidence\":1.7},{\"source\":\"\",\"target\":\"\",\"relation\":\"other\"}],\"warnings\":[\"缺少字段级映射\"]}\n```";
        let model = ScriptedModel::new(vec![reply.to_string()]);
        let files = vec![LineageFile {
            name: "etl.sql".to_string(),
            content: "insert into dwd_orders select * from ods_orders;".to_string(),
        }];
        let analysis = analyze_lineage(&model, &files).await.unwrap();
        assert_eq!(analysis.summary, "orders 来自 ods_orders");
        assert_eq!(analysis.edges.len(), 1);
        assert_eq!(analysis.edges[0].confidence, Some(1.0));
        assert_eq!(analysis.edges[0].relation, "insert_select");
        assert_eq!(analysis.nodes[0].name, "ods_orders");
        assert_eq!(analysis.warnings, vec!["缺少字段级映射"]);
        assert_eq!(analysis.files.len(), 1);
        assert_eq!(model.calls(), 1);
    }

    #[tokio::test]
    async fn rejects_non_json_reply_and_empty_files() {
        let model = Arc::new(ScriptedModel::new(vec!["没有结构化结果".to_string()]));
        let files = vec![LineageFile {
            name: "a.sql".to_string(),
            content: "select 1;".to_string(),
        }];
        let error = analyze_lineage(model.as_ref(), &files).await.unwrap_err();
        assert!(matches!(error, ModelError::Response(_)));
        let empty = vec![LineageFile {
            name: "a.sql".to_string(),
            content: "  ".to_string(),
        }];
        let error = analyze_lineage(model.as_ref(), &empty).await.unwrap_err();
        assert!(matches!(error, ModelError::Rejected(_)));
        assert_eq!(model.calls(), 1);
    }
}
