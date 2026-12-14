use std::path::{Path, PathBuf};
use std::process::Command;

use dbcanon_types::DbCanonError;
use serde::{Deserialize, Serialize};

use crate::command_result;

pub const CLI_ENV: &str = "DBCANON_CLI_PATH";
pub const CLI_NAME: &str = "dbcanon";
pub const MCP_ARGS_PREFIX: &str = "mcp";
pub const READONLY_FLAG: &str = "--allow-readonly-query";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentTarget {
    Claude,
    Cursor,
    Codex,
    Windsurf,
    Antigravity,
}

impl AgentTarget {
    fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "claude" | "claude-code" | "claude_code" => Some(Self::Claude),
            "cursor" => Some(Self::Cursor),
            "codex" | "codex-cli" => Some(Self::Codex),
            "windsurf" => Some(Self::Windsurf),
            "antigravity" | "gemini-antigravity" => Some(Self::Antigravity),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Cursor => "cursor",
            Self::Codex => "codex",
            Self::Windsurf => "windsurf",
            Self::Antigravity => "antigravity",
        }
    }

    fn suggested_path(self) -> &'static str {
        match self {
            Self::Claude => ".mcp.json",
            Self::Cursor => ".cursor/mcp.json",
            Self::Codex => "config.toml",
            Self::Windsurf => "mcp_config.json",
            Self::Antigravity => "mcp_config.json",
        }
    }

    fn format(self) -> &'static str {
        match self {
            Self::Codex => "toml",
            _ => "json",
        }
    }

    fn note(self) -> &'static str {
        match self {
            Self::Antigravity => "不同版本的 Antigravity 配置文件位置可能不同，请以客户端提示为准",
            Self::Claude => "项目级 .mcp.json 可随仓库分发；也可写入用户级配置",
            Self::Cursor => "项目级 .cursor/mcp.json 可随仓库分发",
            Self::Codex => "写入 Codex CLI 的 config.toml 后重启会话",
            Self::Windsurf => "写入 Windsurf 的 mcp_config.json 后重启客户端",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct AgentRootInput {
    pub project_root: String,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub allow_readonly_query: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentEnv {
    pub cli_path: Option<String>,
    pub cli_version: Option<String>,
    pub project_root: String,
    pub hint: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentConfig {
    pub target: String,
    pub format: String,
    pub suggested_path: String,
    pub content: String,
    pub command: String,
    pub note: String,
    pub writable: bool,
    pub written_path: Option<String>,
}

fn is_executable(path: &Path) -> bool {
    path.is_file()
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let suffixes: &[&str] = if cfg!(windows) {
        &["", ".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        for suffix in suffixes {
            let candidate = dir.join(format!("{name}{suffix}"));
            if is_executable(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

pub(crate) fn resolve_cli() -> Option<PathBuf> {
    if let Some(value) = std::env::var_os(CLI_ENV).filter(|value| !value.is_empty()) {
        let path = PathBuf::from(value);
        if is_executable(&path) {
            return Some(path);
        }
    }
    find_in_path(CLI_NAME)
}

fn cli_version(path: &Path) -> Option<String> {
    let output = Command::new(path).arg("--version").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text.lines().next().unwrap_or_default().to_string())
    }
}

fn require_project(input: &str) -> Result<PathBuf, DbCanonError> {
    let text = input.trim();
    if text.is_empty() {
        return Err(DbCanonError::InvalidInput(
            "project root is required".to_string(),
        ));
    }
    Ok(PathBuf::from(text))
}

#[tauri::command]
pub fn agent_env(input: AgentRootInput) -> Result<AgentEnv, String> {
    command_result(|| {
        let root = require_project(&input.project_root)?;
        let path = resolve_cli();
        let version = path.as_deref().and_then(cli_version);
        let detected = path.is_some();
        Ok(AgentEnv {
            cli_path: path.map(|item| item.to_string_lossy().into_owned()),
            cli_version: version,
            project_root: root.to_string_lossy().into_owned(),
            hint: match (detected, &input.allow_readonly_query) {
                (false, _) => {
                    format!("未在 PATH 中找到 {CLI_NAME}；请安装 CLI 或设置环境变量 {CLI_ENV}")
                }
                (true, true) => {
                    "已允许只读查询：外部 Agent 可执行经 AST 白名单校验的只读 SQL，仍禁止任何写操作"
                        .to_string()
                }
                (true, false) => {
                    "默认仅暴露元数据与字典检索工具，不开放任何 SQL 执行能力".to_string()
                }
            },
        })
    })
}

fn args_for(project: &str, allow_readonly_query: bool) -> Vec<String> {
    let mut args = vec![MCP_ARGS_PREFIX.to_string(), project.to_string()];
    if allow_readonly_query {
        args.push(READONLY_FLAG.to_string());
    }
    args
}

fn json_config(project: &str, allow_readonly_query: bool) -> String {
    let args = args_for(project, allow_readonly_query);
    let escaped: Vec<String> = args
        .iter()
        .map(|item| format!("\"{}\"", item.replace('\\', "\\\\").replace('"', "\\\"")))
        .collect();
    format!(
        "{{\n  \"mcpServers\": {{\n    \"dbcanon\": {{\n      \"command\": \"{CLI_NAME}\",\n      \"args\": [{}]\n    }}\n  }}\n}}\n",
        escaped.join(", ")
    )
}

fn toml_config(project: &str, allow_readonly_query: bool) -> String {
    let args = args_for(project, allow_readonly_query);
    let escaped: Vec<String> = args
        .iter()
        .map(|item| format!("\"{}\"", item.replace('\\', "\\\\").replace('"', "\\\"")))
        .collect();
    format!(
        "[mcp_servers.dbcanon]\ncommand = \"{CLI_NAME}\"\nargs = [{}]\n",
        escaped.join(", ")
    )
}

fn command_line(project: &str, allow_readonly_query: bool) -> String {
    let mut parts = vec![CLI_NAME.to_string()];
    parts.extend(args_for(project, allow_readonly_query));
    parts.join(" ")
}

fn write_target(
    root: &Path,
    target: AgentTarget,
    content: &str,
) -> Result<Option<String>, DbCanonError> {
    if target == AgentTarget::Codex {
        return Ok(None);
    }
    let path = root.join(target.suggested_path());
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| DbCanonError::Io(error.to_string()))?;
    }
    std::fs::write(&path, content).map_err(|error| DbCanonError::Io(error.to_string()))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[tauri::command]
pub fn agent_config(input: AgentRootInput) -> Result<AgentConfig, String> {
    command_result(|| {
        let root = require_project(&input.project_root)?;
        let target_name = input.target.as_deref().unwrap_or("claude");
        let target = AgentTarget::parse(target_name).ok_or_else(|| {
            DbCanonError::InvalidInput(format!(
                "未知的外部 Agent: {target_name}；可选 claude / cursor / codex / windsurf / antigravity"
            ))
        })?;
        let project = root.to_string_lossy().into_owned();
        let content = match target.format() {
            "toml" => toml_config(&project, input.allow_readonly_query),
            _ => json_config(&project, input.allow_readonly_query),
        };
        let written = write_target(&root, target, &content)?;
        Ok(AgentConfig {
            target: target.as_str().to_string(),
            format: target.format().to_string(),
            suggested_path: target.suggested_path().to_string(),
            content,
            command: command_line(&project, input.allow_readonly_query),
            note: target.note().to_string(),
            writable: written.is_some(),
            written_path: written,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_config_carries_project_and_flag() {
        let content = json_config("E:/work/demo", true);
        assert!(content.contains("\"mcpServers\""));
        assert!(content.contains("\"mcp\""));
        assert!(content.contains("E:/work/demo"));
        assert!(content.contains(READONLY_FLAG));
    }

    #[test]
    fn json_config_omits_the_flag_by_default() {
        let content = json_config("E:/work/demo", false);
        assert!(!content.contains(READONLY_FLAG));
    }

    #[test]
    fn toml_config_uses_mcp_servers_table() {
        let content = toml_config("E:/work/demo", false);
        assert!(content.starts_with("[mcp_servers.dbcanon]"));
        assert!(content.contains("command = \"dbcanon\""));
    }

    #[test]
    fn targets_map_to_known_paths() {
        assert_eq!(
            AgentTarget::parse("claude").unwrap().suggested_path(),
            ".mcp.json"
        );
        assert_eq!(
            AgentTarget::parse("cursor").unwrap().suggested_path(),
            ".cursor/mcp.json"
        );
        assert_eq!(AgentTarget::parse("codex").unwrap().format(), "toml");
        assert!(AgentTarget::parse("unknown").is_none());
    }

    #[test]
    fn writing_a_target_creates_the_file() {
        let dir = std::env::temp_dir().join(format!("dbcanon-agent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let config = agent_config(AgentRootInput {
            project_root: dir.to_string_lossy().into_owned(),
            target: Some("cursor".to_string()),
            allow_readonly_query: false,
        })
        .unwrap();
        assert!(config.writable);
        let written = config.written_path.unwrap();
        assert!(std::path::Path::new(&written).is_file());
        let codex = agent_config(AgentRootInput {
            project_root: dir.to_string_lossy().into_owned(),
            target: Some("codex".to_string()),
            allow_readonly_query: true,
        })
        .unwrap();
        assert!(!codex.writable);
        assert!(codex.content.contains(READONLY_FLAG));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
