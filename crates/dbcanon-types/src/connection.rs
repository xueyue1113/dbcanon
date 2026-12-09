use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FormKind {
    Standard,
    File,
    Jdbc,
    Mq,
    Mqtt,
    Nacos,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuntimeMode {
    Native,
    File,
    Agent,
    External,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SupportLevel {
    Connect,
    Browse,
    Understand,
    Operate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldKind {
    Text,
    Number,
    Password,
    Switch,
    Path,
    Select,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormField {
    pub key: String,
    pub label: String,
    pub kind: FieldKind,
    pub required: bool,
    #[serde(default)]
    pub default: Option<String>,
    #[serde(default)]
    pub secret: bool,
    #[serde(default)]
    pub placeholder: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionTypeDescriptor {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub default_port: Option<u16>,
    pub form_kind: FormKind,
    pub runtime_mode: RuntimeMode,
    pub support_level: SupportLevel,
    #[serde(default)]
    pub local_file: bool,
    #[serde(default)]
    pub required_fields: Vec<String>,
    #[serde(default)]
    pub fields: Vec<FormField>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    pub enabled: bool,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionProfile {
    pub id: String,
    pub name: String,
    pub type_key: String,
    #[serde(default)]
    pub project_root: String,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub database: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub sqlite_path: Option<String>,
    #[serde(default)]
    pub sql_directory: Option<String>,
    #[serde(default)]
    pub ssl: bool,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub save_password: bool,
    #[serde(default)]
    pub has_password: bool,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DatabaseConnectionInfo {
    pub product: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub database: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionTestResult {
    pub ok: bool,
    pub status: String,
    pub message: String,
    #[serde(default)]
    pub info: Option<DatabaseConnectionInfo>,
}

impl ConnectionTestResult {
    pub fn failure(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            status: "failed".to_string(),
            message: message.into(),
            info: None,
        }
    }
}
