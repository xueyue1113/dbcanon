use std::path::Path;
use std::process::{Command, Output};

pub const DEFAULT_COMMIT_TEMPLATE: &str =
    "patrol: {entry} ({tables} tables / {columns} columns / {issues} issues / {changes} changes)";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitCommitOptions {
    pub enabled: bool,
    pub message_template: String,
    pub program: String,
}

impl Default for GitCommitOptions {
    fn default() -> Self {
        Self {
            enabled: false,
            message_template: DEFAULT_COMMIT_TEMPLATE.to_string(),
            program: "git".to_string(),
        }
    }
}

impl GitCommitOptions {
    pub fn enabled(message_template: Option<String>) -> Self {
        Self {
            enabled: true,
            message_template: message_template
                .unwrap_or_else(|| DEFAULT_COMMIT_TEMPLATE.to_string()),
            program: "git".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitContext {
    pub entry_id: String,
    pub created_at: String,
    pub table_count: usize,
    pub column_count: usize,
    pub issue_count: usize,
    pub new_issues: usize,
    pub change_total: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitOutcome {
    Disabled,
    Committed { hash: String, message: String },
    Skipped { reason: String },
}

impl GitOutcome {
    pub fn is_committed(&self) -> bool {
        matches!(self, GitOutcome::Committed { .. })
    }

    pub fn describe(&self) -> String {
        match self {
            GitOutcome::Disabled => "git commit: disabled".to_string(),
            GitOutcome::Committed { hash, .. } => format!("git commit: {hash}"),
            GitOutcome::Skipped { reason } => format!("git commit: skipped ({reason})"),
        }
    }
}

fn render_message(template: &str, context: &CommitContext) -> String {
    let mut message = template.to_string();
    let pairs = [
        ("{entry}", context.entry_id.clone()),
        ("{timestamp}", context.created_at.clone()),
        ("{tables}", context.table_count.to_string()),
        ("{columns}", context.column_count.to_string()),
        ("{issues}", context.issue_count.to_string()),
        ("{new_issues}", context.new_issues.to_string()),
        ("{changes}", context.change_total.to_string()),
    ];
    for (token, value) in pairs {
        message = message.replace(token, &value);
    }
    if message.trim().is_empty() {
        return render_message(DEFAULT_COMMIT_TEMPLATE, context);
    }
    message
}

fn run(program: &str, root: &Path, args: &[&str]) -> Result<Output, std::io::Error> {
    Command::new(program)
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
}

fn stderr_of(output: &Output) -> String {
    let text = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if text.is_empty() {
        format!("exit code {}", output.status.code().unwrap_or(-1))
    } else {
        text.lines().next().unwrap_or_default().to_string()
    }
}

pub fn commit_archive(
    root: &Path,
    context: &CommitContext,
    options: &GitCommitOptions,
) -> GitOutcome {
    if !options.enabled {
        return GitOutcome::Disabled;
    }
    let program = options.program.as_str();
    let version = match run(program, root, &["--version"]) {
        Ok(output) if output.status.success() => output,
        Ok(output) => {
            return GitOutcome::Skipped {
                reason: format!("{program} --version failed: {}", stderr_of(&output)),
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return GitOutcome::Skipped {
                reason: format!("{program} is not installed"),
            }
        }
        Err(error) => {
            return GitOutcome::Skipped {
                reason: format!("cannot start {program}: {error}"),
            }
        }
    };
    drop(version);
    match run(program, root, &["rev-parse", "--is-inside-work-tree"]) {
        Ok(output) if output.status.success() => {}
        Ok(_) => {
            return GitOutcome::Skipped {
                reason: format!("{} is not inside a git repository", root.display()),
            }
        }
        Err(error) => {
            return GitOutcome::Skipped {
                reason: format!("cannot start {program}: {error}"),
            }
        }
    }
    match run(program, root, &["add", "-A"]) {
        Ok(output) if output.status.success() => {}
        Ok(output) => {
            return GitOutcome::Skipped {
                reason: format!("git add failed: {}", stderr_of(&output)),
            }
        }
        Err(error) => {
            return GitOutcome::Skipped {
                reason: format!("cannot start {program}: {error}"),
            }
        }
    }
    match run(program, root, &["diff", "--cached", "--quiet"]) {
        Ok(output) if output.status.success() => {
            return GitOutcome::Skipped {
                reason: "nothing to commit".to_string(),
            }
        }
        Ok(output) if output.status.code() == Some(1) => {}
        Ok(output) => {
            return GitOutcome::Skipped {
                reason: format!("git diff failed: {}", stderr_of(&output)),
            }
        }
        Err(error) => {
            return GitOutcome::Skipped {
                reason: format!("cannot start {program}: {error}"),
            }
        }
    }
    let message = render_message(&options.message_template, context);
    match run(program, root, &["commit", "-m", &message]) {
        Ok(output) if output.status.success() => {}
        Ok(output) => {
            return GitOutcome::Skipped {
                reason: format!("git commit failed: {}", stderr_of(&output)),
            }
        }
        Err(error) => {
            return GitOutcome::Skipped {
                reason: format!("cannot start {program}: {error}"),
            }
        }
    }
    match run(program, root, &["rev-parse", "HEAD"]) {
        Ok(output) if output.status.success() => GitOutcome::Committed {
            hash: String::from_utf8_lossy(&output.stdout).trim().to_string(),
            message,
        },
        Ok(output) => GitOutcome::Skipped {
            reason: format!("git rev-parse failed: {}", stderr_of(&output)),
        },
        Err(error) => GitOutcome::Skipped {
            reason: format!("cannot start {program}: {error}"),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn temp_root(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "dbcanon-patrol-git-{label}-{}-{nanos}",
            std::process::id()
        ))
    }

    fn context() -> CommitContext {
        CommitContext {
            entry_id: "20261211T141500Z".to_string(),
            created_at: "2026-12-11T14:15:00Z".to_string(),
            table_count: 7,
            column_count: 42,
            issue_count: 3,
            new_issues: 1,
            change_total: 2,
        }
    }

    fn git_available() -> bool {
        Command::new("git")
            .arg("--version")
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false)
    }

    #[test]
    fn disabled_and_missing_git_are_reported_without_failing() {
        let root = temp_root("missing");
        fs::create_dir_all(&root).unwrap();
        assert_eq!(
            commit_archive(&root, &context(), &GitCommitOptions::default()),
            GitOutcome::Disabled
        );

        let mut options = GitCommitOptions::enabled(None);
        options.program = "dbcanon-git-that-does-not-exist".to_string();
        let outcome = commit_archive(&root, &context(), &options);
        match &outcome {
            GitOutcome::Skipped { reason } => assert!(reason.contains("not installed"), "{reason}"),
            other => panic!("unexpected outcome: {other:?}"),
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn message_template_renders_every_placeholder() {
        let message = render_message(
            "{entry} {timestamp} {tables}/{columns}/{issues}/{new_issues}/{changes}",
            &context(),
        );
        assert_eq!(message, "20261211T141500Z 2026-12-11T14:15:00Z 7/42/3/1/2");
        assert_eq!(
            render_message("  ", &context()),
            render_message(DEFAULT_COMMIT_TEMPLATE, &context())
        );
    }

    #[test]
    fn a_directory_outside_a_repository_is_skipped() {
        if !git_available() {
            return;
        }
        let root = temp_root("no-repo");
        fs::create_dir_all(&root).unwrap();
        let outcome = commit_archive(&root, &context(), &GitCommitOptions::enabled(None));
        match &outcome {
            GitOutcome::Skipped { reason } => {
                assert!(reason.contains("not inside a git repository"), "{reason}")
            }
            other => panic!("unexpected outcome: {other:?}"),
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_repository_receives_one_commit_per_patrol() {
        if !git_available() {
            return;
        }
        let root = temp_root("commit");
        fs::create_dir_all(&root).unwrap();
        let init = |args: &[&str]| {
            let output = Command::new("git")
                .args(args)
                .current_dir(&root)
                .output()
                .unwrap();
            assert!(output.status.success(), "{args:?}");
        };
        init(&["init", "-q"]);
        init(&["config", "user.email", "patrol@example.com"]);
        init(&["config", "user.name", "patrol"]);
        fs::create_dir_all(root.join("20261211T141500Z")).unwrap();
        fs::write(root.join("20261211T141500Z/diff.md"), "diff").unwrap();

        let outcome = commit_archive(&root, &context(), &GitCommitOptions::enabled(None));
        match &outcome {
            GitOutcome::Committed { hash, message } => {
                assert_eq!(hash.len(), 40, "{hash}");
                assert!(message.contains("20261211T141500Z"), "{message}");
            }
            other => panic!("unexpected outcome: {other:?}"),
        }

        let again = commit_archive(&root, &context(), &GitCommitOptions::enabled(None));
        match &again {
            GitOutcome::Skipped { reason } => {
                assert!(reason.contains("nothing to commit"), "{reason}")
            }
            other => panic!("unexpected outcome: {other:?}"),
        }
        fs::remove_dir_all(&root).unwrap();
    }
}
