use std::path::{Path, PathBuf};
use std::process::Command;

use dbcanon_types::DbCanonError;
use serde::{Deserialize, Serialize};

use crate::command_result;

pub const CLI_ENV: &str = "DBCANON_CLI_PATH";
pub const CLI_NAME: &str = "dbcanon";
pub const CLI_SOURCE_BUNDLED: &str = "bundled";
pub const CLI_SOURCE_ENV: &str = "env";
pub const CLI_SOURCE_PATH: &str = "path";
pub const CLI_SOURCE_MISSING: &str = "missing";
pub const MCP_ARGS_PREFIX: &str = "mcp";
pub const READONLY_FLAG: &str = "--allow-readonly-query";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentTarget {
    Claude,
    Cursor,
    Codex,
    WorkBuddy,
    Windsurf,
    Antigravity,
}

impl AgentTarget {
    fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "claude" | "claude-code" | "claude_code" => Some(Self::Claude),
            "cursor" => Some(Self::Cursor),
            "codex" | "codex-cli" => Some(Self::Codex),
            "workbuddy" | "work-buddy" | "work_buddy" => Some(Self::WorkBuddy),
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
            Self::WorkBuddy => "workbuddy",
            Self::Windsurf => "windsurf",
            Self::Antigravity => "antigravity",
        }
    }

    fn suggested_path(self) -> &'static str {
        match self {
            Self::Claude => ".mcp.json",
            Self::Cursor => ".cursor/mcp.json",
            Self::Codex => "~/.codex/config.toml",
            Self::WorkBuddy => "~/.workbuddy/mcp.json",
            Self::Windsurf => "~/.codeium/windsurf/mcp_config.json",
            Self::Antigravity => "~/.gemini/antigravity/mcp_config.json",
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
            Self::Claude => "方式一：终端执行下方 claude mcp add 命令；方式二：写入项目根目录 .mcp.json 或 ~/.claude.json 后重启会话",
            Self::Codex => "方式一：终端执行 codex mcp add 命令；方式二：写入 ~/.codex/config.toml（Windows 为 %USERPROFILE%\\.codex\\config.toml）后重启 Codex",
            Self::WorkBuddy => "在 WorkBuddy「设置 → MCP 服务器 → 导入/编辑 JSON」中粘贴以下配置并保存即可生效",
            Self::Antigravity => "打开反重力（Antigravity）右上角「MCP Servers → Manage MCP Servers → View raw config」粘贴保存后点 Refresh 即可",
            Self::Cursor => "写入项目 .cursor/mcp.json（或全局 ~/.cursor/mcp.json），在 Cursor 设置 → MCP 中点击刷新即可",
            Self::Windsurf => "写入 Windsurf 的 mcp_config.json（或在 Cascade MCP 面板点击 View raw config）保存后刷新即可",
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
    #[serde(default)]
    pub write: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentEnv {
    pub cli_path: Option<String>,
    pub cli_version: Option<String>,
    pub project_root: String,
    pub hint: String,
    pub cli_source: String,
    pub app_version: String,
    pub cli_in_path: bool,
    pub bundled_available: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentInstallPathResult {
    pub ok: bool,
    pub cli_path: String,
    pub added_dir: String,
    pub already_present: bool,
    pub message: String,
}

struct CliResolution {
    path: Option<PathBuf>,
    source: &'static str,
    bundled_available: bool,
    cli_in_path: bool,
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
    #[serde(default)]
    pub merged: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AgentVerifyMcpView {
    pub ok: bool,
    #[serde(default)]
    pub cli_path: Option<String>,
    #[serde(default)]
    pub cli_version: Option<String>,
    #[serde(default)]
    pub cli_source: String,
    #[serde(default)]
    pub tool_count: usize,
    #[serde(default)]
    pub resource_count: usize,
    #[serde(default)]
    pub prompt_count: usize,
    #[serde(default)]
    pub table_count: usize,
    #[serde(default)]
    pub lineage_graph_count: usize,
    #[serde(default)]
    pub cleaning_rule_count: usize,
    #[serde(default)]
    pub saved_sql_count: usize,
    #[serde(default)]
    pub open_ai_request_count: usize,
    #[serde(default)]
    pub waiver_count: usize,
    #[serde(default)]
    pub patrol_run_count: usize,
    #[serde(default)]
    pub semantic_mismatch_count: usize,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub error: Option<String>,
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

fn bundled_cli_name() -> &'static str {
    if cfg!(windows) {
        "dbcanon.exe"
    } else {
        CLI_NAME
    }
}

fn bundled_cli_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let candidate = dir.join(bundled_cli_name());
    if is_executable(&candidate) {
        Some(candidate)
    } else {
        None
    }
}

#[cfg(unix)]
fn unix_local_bin_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    if home.is_empty() {
        return None;
    }
    Some(PathBuf::from(home).join(".local").join("bin"))
}

#[cfg(unix)]
fn files_match(src: &Path, dst: &Path) -> bool {
    let (Ok(src_meta), Ok(dst_meta)) = (std::fs::metadata(src), std::fs::metadata(dst)) else {
        return false;
    };
    if !dst_meta.is_file() || src_meta.len() != dst_meta.len() {
        return false;
    }
    match (std::fs::read(src), std::fs::read(dst)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

#[cfg(unix)]
fn set_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(path) {
        let mut perms = meta.permissions();
        perms.set_mode(0o755);
        let _ = std::fs::set_permissions(path, perms);
    }
}

#[cfg(unix)]
fn ensure_symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    if let Ok(meta) = std::fs::symlink_metadata(link) {
        if meta.file_type().is_symlink() {
            if let Ok(existing) = std::fs::read_link(link) {
                if existing == target {
                    return Ok(());
                }
            }
            std::fs::remove_file(link)?;
        } else if meta.is_file() {
            std::fs::remove_file(link)?;
        }
    }
    std::os::unix::fs::symlink(target, link)
}

#[cfg(unix)]
fn sync_unix_cli(bundled: &Path) -> Option<PathBuf> {
    let Some(bin_dir) = unix_local_bin_dir() else {
        return Some(bundled.to_path_buf());
    };
    let stable = bin_dir.join(CLI_NAME);
    if cfg!(target_os = "linux") && std::env::var_os("APPIMAGE").is_some() {
        if std::fs::create_dir_all(&bin_dir).is_ok() {
            if files_match(bundled, &stable) {
                return Some(stable);
            }
            if std::fs::copy(bundled, &stable).is_ok() {
                set_executable(&stable);
                return Some(stable);
            }
        }
        return Some(bundled.to_path_buf());
    }
    if std::fs::symlink_metadata(&stable).is_ok() {
        let _ = ensure_symlink(bundled, &stable);
    }
    Some(bundled.to_path_buf())
}

pub(crate) fn sync_bundled_cli_if_needed() -> Option<PathBuf> {
    let bundled = bundled_cli_path()?;
    #[cfg(unix)]
    {
        sync_unix_cli(&bundled)
    }
    #[cfg(not(unix))]
    {
        Some(bundled)
    }
}

fn resolve_cli_info() -> CliResolution {
    let bundled = bundled_cli_path();
    let bundled_available = bundled.is_some();
    let path_hit = find_in_path(CLI_NAME);
    let cli_in_path = path_hit.is_some();

    if let Some(value) = std::env::var_os(CLI_ENV).filter(|value| !value.is_empty()) {
        let path = PathBuf::from(value);
        if is_executable(&path) {
            return CliResolution {
                path: Some(path),
                source: CLI_SOURCE_ENV,
                bundled_available,
                cli_in_path,
            };
        }
    }

    if bundled_available {
        let path = sync_bundled_cli_if_needed().or(bundled);
        return CliResolution {
            path,
            source: CLI_SOURCE_BUNDLED,
            bundled_available,
            cli_in_path,
        };
    }

    if let Some(path) = path_hit {
        return CliResolution {
            path: Some(path),
            source: CLI_SOURCE_PATH,
            bundled_available,
            cli_in_path,
        };
    }

    CliResolution {
        path: None,
        source: CLI_SOURCE_MISSING,
        bundled_available,
        cli_in_path,
    }
}

pub(crate) fn resolve_cli() -> Option<PathBuf> {
    resolve_cli_info().path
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
        let info = resolve_cli_info();
        let version = info.path.as_deref().and_then(cli_version);
        let hint = match (info.source, input.allow_readonly_query) {
            (CLI_SOURCE_MISSING, _) => {
                "未检测到 dbcanon CLI。桌面发布版已内置 CLI，可升级或重新安装桌面版，也可手动下载对应系统的 CLI 并加入 PATH 后点击「重新检测」。"
                    .to_string()
            }
            (CLI_SOURCE_BUNDLED, true) => {
                "已检测到内置 dbcanon CLI，将随桌面版自动同步升级；已允许只读查询（AST 白名单校验，仍禁止任何写操作）"
                    .to_string()
            }
            (CLI_SOURCE_BUNDLED, false) => {
                "已检测到内置 dbcanon CLI，将随桌面版自动同步升级；默认仅暴露元数据与字典检索工具，不开放任何 SQL 执行能力"
                    .to_string()
            }
            (_, true) => {
                "已允许只读查询：外部 Agent 可执行经 AST 白名单校验的只读 SQL，仍禁止任何写操作"
                    .to_string()
            }
            (_, false) => {
                "默认仅暴露元数据与字典检索工具，不开放任何 SQL 执行能力".to_string()
            }
        };
        Ok(AgentEnv {
            cli_path: info.path.map(|item| item.to_string_lossy().into_owned()),
            cli_version: version,
            project_root: root.to_string_lossy().into_owned(),
            hint,
            cli_source: info.source.to_string(),
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            cli_in_path: info.cli_in_path,
            bundled_available: info.bundled_available,
        })
    })
}

#[cfg(windows)]
fn install_cli_path_impl(cli_path: &Path) -> Result<AgentInstallPathResult, DbCanonError> {
    let dir = cli_path
        .parent()
        .ok_or_else(|| DbCanonError::InvalidInput("无法解析 dbcanon CLI 所在目录".to_string()))?;
    let dir_str = dir.to_string_lossy().into_owned();
    let script = "$ErrorActionPreference = 'Stop'\n\
$target = $env:DBCANON_ADD_PATH_DIR.TrimEnd('\\', '/')\n\
$current = [Environment]::GetEnvironmentVariable('Path', 'User')\n\
$parts = @()\n\
if ($current) {\n\
    $parts = $current -split ';' | Where-Object { $_ -and $_.Trim() -ne '' }\n\
}\n\
$exists = $false\n\
foreach ($part in $parts) {\n\
    if ($part.Trim().TrimEnd('\\', '/').Equals($target, [System.StringComparison]::OrdinalIgnoreCase)) {\n\
        $exists = $true\n\
        break\n\
    }\n\
}\n\
if ($exists) {\n\
    Write-Output 'ALREADY_PRESENT'\n\
} else {\n\
    $next = if ($parts.Count -gt 0) { ($parts + $env:DBCANON_ADD_PATH_DIR) -join ';' } else { $env:DBCANON_ADD_PATH_DIR }\n\
    [Environment]::SetEnvironmentVariable('Path', $next, 'User')\n\
    Write-Output 'ADDED'\n\
}";
    let output = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("DBCANON_ADD_PATH_DIR", dir)
        .output()
        .map_err(|error| DbCanonError::Io(format!("执行 PowerShell 失败: {error}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(DbCanonError::Io(format!("写入用户 PATH 失败: {stderr}")));
    }
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let already_present = stdout == "ALREADY_PRESENT";
    let mut current_paths: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|raw| std::env::split_paths(&raw).collect())
        .unwrap_or_default();
    let norm_dir = dir_str.trim_end_matches(['\\', '/']).to_ascii_lowercase();
    let in_proc = current_paths.iter().any(|p| {
        p.to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_ascii_lowercase()
            == norm_dir
    });
    if !in_proc {
        current_paths.push(dir.to_path_buf());
        if let Ok(joined) = std::env::join_paths(current_paths) {
            std::env::set_var("PATH", joined);
        }
    }
    let message = if already_present {
        format!("目录已在用户 PATH 中：{dir_str}")
    } else {
        format!("已将目录加入用户 PATH（无需管理员权限），新开终端即可直接运行 dbcanon：{dir_str}")
    };
    Ok(AgentInstallPathResult {
        ok: true,
        cli_path: cli_path.to_string_lossy().into_owned(),
        added_dir: dir_str,
        already_present,
        message,
    })
}

#[cfg(not(windows))]
fn install_cli_path_impl(cli_path: &Path) -> Result<AgentInstallPathResult, DbCanonError> {
    let bin_dir = unix_local_bin_dir().ok_or_else(|| {
        DbCanonError::InvalidInput("未检测到 HOME 环境变量，无法创建 ~/.local/bin".to_string())
    })?;
    std::fs::create_dir_all(&bin_dir)
        .map_err(|error| DbCanonError::Io(format!("创建 ~/.local/bin 失败: {error}")))?;
    let stable = bin_dir.join(CLI_NAME);
    if ensure_symlink(cli_path, &stable).is_err() {
        std::fs::copy(cli_path, &stable).map_err(|error| {
            DbCanonError::Io(format!("复制 dbcanon 到 ~/.local/bin 失败: {error}"))
        })?;
        set_executable(&stable);
    }
    let dir_str = bin_dir.to_string_lossy().into_owned();
    let already_present = std::env::var_os("PATH")
        .map(|raw| std::env::split_paths(&raw).any(|p| p == bin_dir))
        .unwrap_or(false);
    let message = if already_present {
        format!("已同步 CLI 到 {}，且该目录已在 PATH 中", stable.display())
    } else {
        format!(
            "已同步 CLI 到 {}；若终端找不到命令，请将 {dir_str} 加入 Shell PATH（如 export PATH=\"{dir_str}:$PATH\"）",
            stable.display()
        )
    };
    Ok(AgentInstallPathResult {
        ok: true,
        cli_path: stable.to_string_lossy().into_owned(),
        added_dir: dir_str,
        already_present,
        message,
    })
}

#[tauri::command]
pub fn agent_install_cli_path() -> Result<AgentInstallPathResult, String> {
    command_result(|| {
        let info = resolve_cli_info();
        let cli_path = bundled_cli_path().or(info.path).ok_or_else(|| {
            DbCanonError::InvalidInput(
                "未找到可注册的内置 dbcanon CLI，请先安装桌面发布版".to_string(),
            )
        })?;
        install_cli_path_impl(&cli_path)
    })
}

fn escape_quoted(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn quote_cli_arg(value: &str) -> String {
    if value.chars().any(char::is_whitespace) {
        format!("\"{}\"", value.replace('"', "\\\""))
    } else {
        value.to_string()
    }
}

fn args_for(project: &str, allow_readonly_query: bool) -> Vec<String> {
    let mut args = vec![MCP_ARGS_PREFIX.to_string(), project.to_string()];
    if allow_readonly_query {
        args.push(READONLY_FLAG.to_string());
    }
    args
}

fn json_config(command: &str, project: &str, allow_readonly_query: bool) -> String {
    let args = args_for(project, allow_readonly_query);
    let escaped: Vec<String> = args
        .iter()
        .map(|item| format!("\"{}\"", escape_quoted(item)))
        .collect();
    let escaped_command = escape_quoted(command);
    format!(
        "{{\n  \"mcpServers\": {{\n    \"dbcanon\": {{\n      \"command\": \"{escaped_command}\",\n      \"args\": [{}]\n    }}\n  }}\n}}\n",
        escaped.join(", ")
    )
}

fn toml_config(command: &str, project: &str, allow_readonly_query: bool) -> String {
    let args = args_for(project, allow_readonly_query);
    let escaped: Vec<String> = args
        .iter()
        .map(|item| format!("\"{}\"", escape_quoted(item)))
        .collect();
    let escaped_command = escape_quoted(command);
    format!(
        "[mcp_servers.dbcanon]\ncommand = \"{escaped_command}\"\nargs = [{}]\n",
        escaped.join(", ")
    )
}

fn command_line(command: &str, project: &str, allow_readonly_query: bool) -> String {
    let mut parts = vec![quote_cli_arg(command)];
    for arg in args_for(project, allow_readonly_query) {
        parts.push(quote_cli_arg(&arg));
    }
    parts.join(" ")
}

fn user_home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let var = "USERPROFILE";
    #[cfg(not(windows))]
    let var = "HOME";
    let value = std::env::var_os(var)?;
    if value.is_empty() {
        return None;
    }
    Some(PathBuf::from(value))
}

fn target_disk_path(root: &Path, target: AgentTarget) -> Option<PathBuf> {
    let suggested = target.suggested_path();
    if let Some(rel) = suggested.strip_prefix("~/") {
        user_home_dir().map(|home| home.join(rel))
    } else {
        Some(root.join(suggested))
    }
}

fn merge_json_mcp_config(
    existing: &str,
    command: &str,
    project: &str,
    allow_readonly_query: bool,
) -> Result<String, DbCanonError> {
    let mut doc: serde_json::Value = serde_json::from_str(existing).map_err(|error| {
        DbCanonError::Parse(format!(
            "现有 MCP 配置文件 JSON 无效，已中止写入以防止覆盖原有配置：{error}"
        ))
    })?;
    let Some(root_obj) = doc.as_object_mut() else {
        return Err(DbCanonError::Parse(
            "现有 MCP 配置文件根节点不是 JSON 对象，已中止写入以防止覆盖原有配置".to_string(),
        ));
    };
    let servers_val = root_obj
        .entry("mcpServers".to_string())
        .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
    let Some(servers_obj) = servers_val.as_object_mut() else {
        return Err(DbCanonError::Parse(
            "现有 MCP 配置文件中的 mcpServers 不是 JSON 对象，已中止写入以防止覆盖原有配置"
                .to_string(),
        ));
    };
    let args = args_for(project, allow_readonly_query);
    servers_obj.insert(
        "dbcanon".to_string(),
        serde_json::json!({
            "command": command,
            "args": args
        }),
    );
    let mut formatted = serde_json::to_string_pretty(&doc)
        .map_err(|error| DbCanonError::Parse(format!("序列化 MCP JSON 配置失败：{error}")))?;
    formatted.push('\n');
    Ok(formatted)
}

fn merge_toml_mcp_config(
    existing: &str,
    command: &str,
    project: &str,
    allow_readonly_query: bool,
) -> String {
    let block = toml_config(command, project, allow_readonly_query);
    let block_trimmed = block.trim_end_matches('\n');
    let mut out_lines: Vec<String> = Vec::new();
    let mut skipping = false;
    let mut replaced = false;

    for line in existing.lines() {
        let trimmed = line.trim();
        if trimmed == "[mcp_servers.dbcanon]" {
            if !replaced {
                if let Some(last) = out_lines.last() {
                    if !last.trim().is_empty() {
                        out_lines.push(String::new());
                    }
                }
                for bl in block_trimmed.lines() {
                    out_lines.push(bl.to_string());
                }
                replaced = true;
            }
            skipping = true;
            continue;
        }
        if skipping {
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                skipping = false;
                if let Some(last) = out_lines.last() {
                    if !last.trim().is_empty() {
                        out_lines.push(String::new());
                    }
                }
                out_lines.push(line.to_string());
            }
            continue;
        }
        out_lines.push(line.to_string());
    }

    if !replaced {
        while out_lines.last().is_some_and(|l| l.trim().is_empty()) {
            out_lines.pop();
        }
        if !out_lines.is_empty() {
            out_lines.push(String::new());
        }
        for bl in block_trimmed.lines() {
            out_lines.push(bl.to_string());
        }
    }

    let mut result = out_lines.join("\n");
    result.push('\n');
    result
}

fn write_target(
    root: &Path,
    target: AgentTarget,
    command: &str,
    project: &str,
    allow_readonly_query: bool,
    snippet: &str,
) -> Result<(Option<String>, bool), DbCanonError> {
    let Some(path) = target_disk_path(root, target) else {
        return Ok((None, false));
    };
    let (final_content, merged) = if path.is_file() {
        let existing = std::fs::read_to_string(&path).map_err(|error| {
            DbCanonError::Io(format!(
                "读取现有 MCP 配置失败 ({}): {error}",
                path.display()
            ))
        })?;
        let merged_text = match target.format() {
            "toml" => merge_toml_mcp_config(&existing, command, project, allow_readonly_query),
            _ => merge_json_mcp_config(&existing, command, project, allow_readonly_query)?,
        };
        (merged_text, true)
    } else {
        (snippet.to_string(), false)
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| DbCanonError::Io(error.to_string()))?;
    }
    std::fs::write(&path, final_content).map_err(|error| DbCanonError::Io(error.to_string()))?;
    Ok((Some(path.to_string_lossy().into_owned()), merged))
}

#[tauri::command]
pub fn agent_config(input: AgentRootInput) -> Result<AgentConfig, String> {
    command_result(|| {
        let root = require_project(&input.project_root)?;
        let target_name = input.target.as_deref().unwrap_or("claude");
        let target = AgentTarget::parse(target_name).ok_or_else(|| {
            DbCanonError::InvalidInput(format!(
                "未知的外部 Agent: {target_name}；可选 claude / codex / workbuddy / antigravity / cursor / windsurf"
            ))
        })?;
        let project = root.to_string_lossy().into_owned();
        let info = resolve_cli_info();
        let resolved_command = match (info.source, info.path.as_deref()) {
            (CLI_SOURCE_BUNDLED | CLI_SOURCE_ENV, Some(path)) => {
                path.to_string_lossy().into_owned()
            }
            _ => CLI_NAME.to_string(),
        };
        let content = match target.format() {
            "toml" => toml_config(&resolved_command, &project, input.allow_readonly_query),
            _ => json_config(&resolved_command, &project, input.allow_readonly_query),
        };
        let writable = target_disk_path(&root, target).is_some();
        let (written, merged) = if input.write {
            write_target(
                &root,
                target,
                &resolved_command,
                &project,
                input.allow_readonly_query,
                &content,
            )?
        } else {
            (None, false)
        };
        Ok(AgentConfig {
            target: target.as_str().to_string(),
            format: target.format().to_string(),
            suggested_path: target.suggested_path().to_string(),
            content,
            command: command_line(&resolved_command, &project, input.allow_readonly_query),
            note: target.note().to_string(),
            writable,
            written_path: written,
            merged,
        })
    })
}

fn hide_console_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

#[tauri::command]
pub fn agent_verify_mcp(input: AgentRootInput) -> Result<AgentVerifyMcpView, String> {
    command_result(|| {
        let root = require_project(&input.project_root)?;
        let info = resolve_cli_info();
        let Some(cli_path) = info.path else {
            return Ok(AgentVerifyMcpView {
                ok: false,
                cli_path: None,
                cli_version: None,
                cli_source: info.source.to_string(),
                error: Some("未找到内置或外部 dbcanon CLI".to_string()),
                ..AgentVerifyMcpView::default()
            });
        };
        let cli_path_str = cli_path.to_string_lossy().into_owned();
        let version = cli_version(&cli_path);
        let mut cmd = Command::new(&cli_path);
        cmd.arg(MCP_ARGS_PREFIX)
            .arg(root.to_string_lossy().into_owned())
            .arg("--verify");
        if input.allow_readonly_query {
            cmd.arg(READONLY_FLAG);
        }
        hide_console_window(&mut cmd);
        let output = match cmd.output() {
            Ok(output) => output,
            Err(error) => {
                return Ok(AgentVerifyMcpView {
                    ok: false,
                    cli_path: Some(cli_path_str),
                    cli_version: version,
                    cli_source: info.source.to_string(),
                    error: Some(format!("执行 dbcanon mcp --verify 失败：{error}")),
                    ..AgentVerifyMcpView::default()
                });
            }
        };
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if !output.status.success() {
            let reason = if !stderr.is_empty() {
                stderr
            } else if !stdout.is_empty() {
                stdout
            } else {
                format!("CLI 退出码：{}", output.status)
            };
            return Ok(AgentVerifyMcpView {
                ok: false,
                cli_path: Some(cli_path_str),
                cli_version: version,
                cli_source: info.source.to_string(),
                error: Some(reason),
                ..AgentVerifyMcpView::default()
            });
        }
        match serde_json::from_str::<AgentVerifyMcpView>(&stdout) {
            Ok(mut parsed) => {
                if parsed.cli_path.is_none() {
                    parsed.cli_path = Some(cli_path_str);
                }
                if parsed.cli_version.is_none() {
                    parsed.cli_version = version;
                }
                if parsed.cli_source.is_empty() {
                    parsed.cli_source = info.source.to_string();
                }
                Ok(parsed)
            }
            Err(error) => Ok(AgentVerifyMcpView {
                ok: false,
                cli_path: Some(cli_path_str),
                cli_version: version,
                cli_source: info.source.to_string(),
                error: Some(format!(
                    "MCP 自检返回非 JSON 输出（{error}）：{}",
                    stdout.chars().take(240).collect::<String>()
                )),
                ..AgentVerifyMcpView::default()
            }),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_config_carries_project_and_flag() {
        let content = json_config(CLI_NAME, "E:/work/demo", true);
        assert!(content.contains("\"mcpServers\""));
        assert!(content.contains("\"mcp\""));
        assert!(content.contains("E:/work/demo"));
        assert!(content.contains(READONLY_FLAG));
    }

    #[test]
    fn json_config_omits_the_flag_by_default() {
        let content = json_config(CLI_NAME, "E:/work/demo", false);
        assert!(!content.contains(READONLY_FLAG));
    }

    #[test]
    fn toml_config_uses_mcp_servers_table() {
        let content = toml_config(CLI_NAME, "E:/work/demo", false);
        assert!(content.starts_with("[mcp_servers.dbcanon]"));
        assert!(content.contains("command = \"dbcanon\""));
    }

    #[test]
    fn configs_escape_windows_paths_with_backslashes_and_spaces() {
        let win_cmd = "D:\\Program Files\\dbcanon\\dbcanon.exe";
        let escaped = "D:\\\\Program Files\\\\dbcanon\\\\dbcanon.exe";
        let json = json_config(win_cmd, "E:/work/demo", false);
        assert!(json.contains(&format!("\"command\": \"{escaped}\"")));
        let toml = toml_config(win_cmd, "E:/work/demo", true);
        assert!(toml.contains(&format!("command = \"{escaped}\"")));
    }

    #[test]
    fn command_line_quotes_paths_with_spaces_only() {
        assert_eq!(
            command_line(CLI_NAME, "E:/work/demo", false),
            "dbcanon mcp E:/work/demo"
        );
        assert_eq!(
            command_line(
                "D:\\Program Files\\dbcanon\\dbcanon.exe",
                "E:/my work/demo",
                true
            ),
            "\"D:\\Program Files\\dbcanon\\dbcanon.exe\" mcp \"E:/my work/demo\" --allow-readonly-query"
        );
    }

    #[test]
    fn agent_env_reports_source_and_app_version() {
        let env = agent_env(AgentRootInput {
            project_root: "E:/work/demo".to_string(),
            target: None,
            allow_readonly_query: false,
            write: false,
        })
        .unwrap();
        assert_eq!(env.app_version, env!("CARGO_PKG_VERSION"));
        assert!(matches!(
            env.cli_source.as_str(),
            CLI_SOURCE_BUNDLED | CLI_SOURCE_ENV | CLI_SOURCE_PATH | CLI_SOURCE_MISSING
        ));
        let _ = env.cli_in_path;
        let _ = env.bundled_available;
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
        assert_eq!(
            AgentTarget::parse("workbuddy").unwrap().suggested_path(),
            "~/.workbuddy/mcp.json"
        );
        assert_eq!(
            AgentTarget::parse("work-buddy").unwrap().as_str(),
            "workbuddy"
        );
        assert_eq!(AgentTarget::parse("workbuddy").unwrap().format(), "json");
        assert!(AgentTarget::parse("workbuddy")
            .unwrap()
            .note()
            .contains("WorkBuddy"));
        assert_eq!(
            AgentTarget::parse("antigravity").unwrap().suggested_path(),
            "~/.gemini/antigravity/mcp_config.json"
        );
        assert_eq!(
            AgentTarget::parse("gemini-antigravity").unwrap().as_str(),
            "antigravity"
        );
        assert!(AgentTarget::parse("antigravity")
            .unwrap()
            .note()
            .contains("Antigravity"));
        assert!(AgentTarget::parse("unknown").is_none());
    }

    #[test]
    fn preview_never_writes_and_write_safely_merges_existing_configs() {
        let dir = std::env::temp_dir().join(format!("dbcanon-agent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let preview = agent_config(AgentRootInput {
            project_root: dir.to_string_lossy().into_owned(),
            target: Some("cursor".to_string()),
            allow_readonly_query: false,
            write: false,
        })
        .unwrap();
        assert!(preview.written_path.is_none());
        assert!(!preview.merged);
        assert!(!dir.join(".cursor/mcp.json").exists());

        let cursor_path = dir.join(".cursor/mcp.json");
        std::fs::create_dir_all(cursor_path.parent().unwrap()).unwrap();
        std::fs::write(
            &cursor_path,
            "{\n  \"customFlag\": true,\n  \"mcpServers\": {\n    \"other\": { \"command\": \"npx\", \"args\": [\"foo\"] }\n  }\n}\n",
        )
        .unwrap();

        let merged_cfg = agent_config(AgentRootInput {
            project_root: dir.to_string_lossy().into_owned(),
            target: Some("cursor".to_string()),
            allow_readonly_query: true,
            write: true,
        })
        .unwrap();
        assert!(merged_cfg.writable);
        assert!(merged_cfg.merged);
        let written = merged_cfg.written_path.unwrap();
        let disk_text = std::fs::read_to_string(&written).unwrap();
        let disk_json: serde_json::Value = serde_json::from_str(&disk_text).unwrap();
        assert_eq!(disk_json["customFlag"], true);
        assert_eq!(disk_json["mcpServers"]["other"]["command"], "npx");
        assert!(disk_json["mcpServers"]["dbcanon"]["args"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == READONLY_FLAG));

        let codex = agent_config(AgentRootInput {
            project_root: dir.to_string_lossy().into_owned(),
            target: Some("codex".to_string()),
            allow_readonly_query: true,
            write: false,
        })
        .unwrap();
        assert!(codex.written_path.is_none());
        assert!(codex.content.contains(READONLY_FLAG));

        let workbuddy = agent_config(AgentRootInput {
            project_root: dir.to_string_lossy().into_owned(),
            target: Some("workbuddy".to_string()),
            allow_readonly_query: false,
            write: false,
        })
        .unwrap();
        assert!(workbuddy.written_path.is_none());
        assert_eq!(workbuddy.format, "json");
        assert_eq!(workbuddy.suggested_path, "~/.workbuddy/mcp.json");

        let antigravity = agent_config(AgentRootInput {
            project_root: dir.to_string_lossy().into_owned(),
            target: Some("antigravity".to_string()),
            allow_readonly_query: false,
            write: false,
        })
        .unwrap();
        assert!(antigravity.written_path.is_none());
        assert_eq!(antigravity.format, "json");
        assert_eq!(
            antigravity.suggested_path,
            "~/.gemini/antigravity/mcp_config.json"
        );

        std::fs::write(&cursor_path, "{ broken json").unwrap();
        let err = agent_config(AgentRootInput {
            project_root: dir.to_string_lossy().into_owned(),
            target: Some("cursor".to_string()),
            allow_readonly_query: false,
            write: true,
        })
        .unwrap_err();
        assert!(err.contains("JSON"));
        assert_eq!(
            std::fs::read_to_string(&cursor_path).unwrap(),
            "{ broken json"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn merge_json_and_toml_preserve_unrelated_entries() {
        let json_out = merge_json_mcp_config(
            "{\"theme\":\"dark\",\"mcpServers\":{\"fs\":{\"command\":\"node\"}}}",
            CLI_NAME,
            "E:/work/demo",
            true,
        )
        .unwrap();
        let val: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(val["theme"], "dark");
        assert_eq!(val["mcpServers"]["fs"]["command"], "node");
        assert_eq!(val["mcpServers"]["dbcanon"]["command"], CLI_NAME);
        assert!(merge_json_mcp_config("[1,2,3]", CLI_NAME, "E:/work/demo", false).is_err());

        let appended = merge_toml_mcp_config(
            "model = \"gpt-5\"\n\n[mcp_servers.other]\ncommand = \"npx\"\n",
            CLI_NAME,
            "E:/work/demo",
            false,
        );
        assert!(appended.contains("model = \"gpt-5\""));
        assert!(appended.contains("[mcp_servers.other]"));
        assert!(appended.contains("[mcp_servers.dbcanon]"));

        let replaced = merge_toml_mcp_config(
            "model = \"gpt-5\"\n\n[mcp_servers.dbcanon]\ncommand = \"old\"\nargs = [\"mcp\", \"old\"]\n\n[mcp_servers.keep]\ncommand = \"keep\"\n",
            CLI_NAME,
            "E:/new",
            true,
        );
        assert!(replaced.contains("model = \"gpt-5\""));
        assert!(!replaced.contains("command = \"old\""));
        assert!(replaced.contains("E:/new"));
        assert!(replaced.contains(READONLY_FLAG));
        assert!(replaced.contains("[mcp_servers.keep]\ncommand = \"keep\""));
    }
}
