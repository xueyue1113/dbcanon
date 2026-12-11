use std::collections::VecDeque;
use std::sync::Mutex;

use async_trait::async_trait;
use dbcanon_types::{Catalog, ColumnMeta, TableMeta};

use crate::chat::{ChatRequest, ChatResponse, Model, ModelError};
use crate::guard::{assert_metadata_payload, GuardError};

pub const ROW_SENTINELS: [&str; 3] = ["13800138000", "张伟", "row-sentinel-42"];

fn column(name: &str, data_type: &str, comment: Option<&str>) -> ColumnMeta {
    ColumnMeta {
        name: name.to_string(),
        data_type: data_type.to_string(),
        nullable: true,
        comment: comment.map(str::to_string),
        primary_key: false,
        unique: false,
        comment_source: None,
    }
}

fn table(name: &str, columns: Vec<ColumnMeta>) -> TableMeta {
    TableMeta {
        name: name.to_string(),
        kind: "table".to_string(),
        comment: None,
        columns,
    }
}

pub fn sample_catalog() -> Catalog {
    Catalog {
        foreign_keys: Default::default(),
        tables: vec![
            table(
                "bseg",
                vec![
                    column("MANDT", "varchar", Some("Client")),
                    column("BUKRS", "varchar", None),
                    column("BELNR", "varchar", None),
                ],
            ),
            table(
                "kna1",
                vec![
                    column("MANDT", "varchar", Some("Client")),
                    column("BUKRS", "varchar", None),
                    column("NAME1", "varchar", None),
                ],
            ),
            table(
                "e070",
                vec![
                    column("MANDT", "varchar", Some("集团")),
                    column("TRKORR", "varchar", None),
                ],
            ),
        ],
    }
}

pub fn assert_guard_rejects_rows() {
    let payload = serde_json::json!({
        "task": "draft_comments",
        "fields": [{"table": "bseg", "column": "BUKRS"}],
        "rows": [["13800138000", "张伟"]],
    });
    assert!(matches!(
        assert_metadata_payload(&payload),
        Err(GuardError::ForbiddenKey { .. })
    ));
    let renamed = serde_json::json!({
        "task": "explain_issue",
        "preview": [["row-sentinel-42", "张伟"]],
    });
    assert!(matches!(
        assert_metadata_payload(&renamed),
        Err(GuardError::RowArray { .. })
    ));
}

#[derive(Debug)]
pub struct ScriptedModel {
    replies: Mutex<VecDeque<String>>,
    calls: Mutex<Vec<ChatRequest>>,
}

impl ScriptedModel {
    pub fn new(replies: Vec<String>) -> Self {
        Self {
            replies: Mutex::new(replies.into()),
            calls: Mutex::new(Vec::new()),
        }
    }

    pub fn calls(&self) -> usize {
        self.calls.lock().map(|calls| calls.len()).unwrap_or(0)
    }

    pub fn requests(&self) -> Vec<ChatRequest> {
        self.calls
            .lock()
            .map(|calls| calls.clone())
            .unwrap_or_default()
    }
}

#[async_trait]
impl Model for ScriptedModel {
    async fn complete(&self, request: &ChatRequest) -> Result<ChatResponse, ModelError> {
        self.calls
            .lock()
            .map_err(|_| ModelError::Request("scripted model lock poisoned".to_string()))?
            .push(request.clone());
        let reply = self
            .replies
            .lock()
            .map_err(|_| ModelError::Request("scripted model lock poisoned".to_string()))?
            .pop_front()
            .ok_or_else(|| ModelError::Rejected("no scripted reply left".to_string()))?;
        Ok(ChatResponse { content: reply })
    }
}
