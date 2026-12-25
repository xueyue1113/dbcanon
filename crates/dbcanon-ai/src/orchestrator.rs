use crate::studio::{match_slash_command, AiPersona, ChatSession};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Pending,
    Running,
    Done,
    Skipped,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanStep {
    pub id: String,
    pub index: usize,
    pub title: String,
    pub persona: AiPersona,
    pub tool_hint: Option<String>,
    pub status: StepStatus,
    pub output_summary: Option<String>,
}

impl PlanStep {
    pub fn new(
        id: impl Into<String>,
        index: usize,
        title: impl Into<String>,
        persona: AiPersona,
        tool_hint: Option<&str>,
    ) -> Self {
        Self {
            id: id.into(),
            index,
            title: title.into(),
            persona,
            tool_hint: tool_hint.map(str::to_string),
            status: StepStatus::Pending,
            output_summary: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionPlan {
    pub id: String,
    pub goal: String,
    pub steps: Vec<PlanStep>,
    pub paused: bool,
    pub active_step: Option<usize>,
}

impl ExecutionPlan {
    pub fn for_slash_command(id: impl Into<String>, input: &str) -> Option<Self> {
        let (def, rest) = match_slash_command(input)?;
        let target = if rest.is_empty() {
            "current scope".to_string()
        } else {
            rest
        };
        let mut steps: Vec<PlanStep> = def
            .default_tools
            .iter()
            .enumerate()
            .map(|(idx, tool)| {
                PlanStep::new(
                    format!("step_{}", idx + 1),
                    idx,
                    format!("Run {tool} for {target}"),
                    def.persona,
                    Some(tool.as_str()),
                )
            })
            .collect();
        let synth_idx = steps.len();
        steps.push(PlanStep::new(
            format!("step_{}", synth_idx + 1),
            synth_idx,
            format!("Synthesize {} response for {target}", def.title_en),
            def.persona,
            None,
        ));
        Some(Self {
            id: id.into(),
            goal: format!("{} {target}", def.command),
            steps,
            paused: false,
            active_step: None,
        })
    }

    pub fn for_query(id: impl Into<String>, goal: impl Into<String>, persona: AiPersona) -> Self {
        let goal = goal.into();
        let steps = vec![
            PlanStep::new(
                "step_1",
                0,
                "Collect scoped metadata and knowledge evidence",
                persona,
                Some("search_knowledge_base"),
            ),
            PlanStep::new(
                "step_2",
                1,
                "Cross-check schema semantics, lineage, or security controls",
                persona,
                Some("list_tables"),
            ),
            PlanStep::new(
                "step_3",
                2,
                "Verify citations and draft grounded response",
                persona,
                None,
            ),
        ];
        Self {
            id: id.into(),
            goal,
            steps,
            paused: false,
            active_step: None,
        }
    }

    pub fn transition_step(
        &mut self,
        index: usize,
        status: StepStatus,
        summary: Option<String>,
    ) -> bool {
        let Some(step) = self.steps.get_mut(index) else {
            return false;
        };
        step.status = status;
        if let Some(text) = summary {
            step.output_summary = Some(text);
        }
        self.active_step = match status {
            StepStatus::Running => Some(index),
            StepStatus::Done | StepStatus::Skipped | StepStatus::Failed => {
                if self.active_step == Some(index) {
                    None
                } else {
                    self.active_step
                }
            }
            StepStatus::Pending => self.active_step,
        };
        true
    }

    pub fn next_pending_index(&self) -> Option<usize> {
        if self.paused {
            return None;
        }
        self.steps
            .iter()
            .find(|s| s.status == StepStatus::Pending)
            .map(|s| s.index)
    }

    pub fn pause(&mut self) {
        self.paused = true;
    }

    pub fn resume(&mut self) {
        self.paused = false;
    }

    pub fn is_complete(&self) -> bool {
        !self.steps.is_empty()
            && self.steps.iter().all(|s| {
                matches!(
                    s.status,
                    StepStatus::Done | StepStatus::Skipped | StepStatus::Failed
                )
            })
    }

    pub fn progress_ratio(&self) -> f64 {
        if self.steps.is_empty() {
            return 1.0;
        }
        let finished = self
            .steps
            .iter()
            .filter(|s| {
                matches!(
                    s.status,
                    StepStatus::Done | StepStatus::Skipped | StepStatus::Failed
                )
            })
            .count();
        finished as f64 / self.steps.len() as f64
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CouncilVerdict {
    pub topic: String,
    pub persona: AiPersona,
    pub stance: String,
    pub findings: Vec<String>,
    pub risk_level: String,
    pub recommendation: String,
}

pub fn build_governance_council_plan(topic: &str) -> Vec<PlanStep> {
    let target = topic.trim();
    vec![
        PlanStep::new(
            "council_architect",
            0,
            format!("Architect review: layering and lineage for {target}"),
            AiPersona::WarehouseArchitect,
            Some("get_warehouse_architecture"),
        ),
        PlanStep::new(
            "council_security",
            1,
            format!("Security review: PII and compliance gaps for {target}"),
            AiPersona::SecurityOfficer,
            Some("check_compliance_gap"),
        ),
        PlanStep::new(
            "council_dba",
            2,
            format!("DBA review: DDL, indexing, and query cost for {target}"),
            AiPersona::DbaAdvisor,
            Some("lint_ddl_draft"),
        ),
        PlanStep::new(
            "council_standards",
            3,
            format!("Standards review: naming, glossary, and quality for {target}"),
            AiPersona::GovernanceExpert,
            Some("audit_field_standards"),
        ),
    ]
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArenaProfileMetrics {
    pub model_profile_id: String,
    pub model_name: String,
    pub latency_ms: u64,
    pub tool_calls: usize,
    pub sql_safe: bool,
    pub citation_score: f64,
    pub answer_preview: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArenaComparison {
    pub prompt: String,
    pub left: ArenaProfileMetrics,
    pub right: ArenaProfileMetrics,
    pub winner: Option<String>,
    pub summary: String,
}

impl ArenaComparison {
    pub fn compare(
        prompt: impl Into<String>,
        left: ArenaProfileMetrics,
        right: ArenaProfileMetrics,
    ) -> Self {
        let left_score = score_arena_candidate(&left);
        let right_score = score_arena_candidate(&right);
        let (winner, summary) = if (left_score - right_score).abs() < 1e-6 {
            (
                None,
                format!(
                    "Tie between {} and {} (score {:.2})",
                    left.model_name, right.model_name, left_score
                ),
            )
        } else if left_score > right_score {
            (
                Some(left.model_profile_id.clone()),
                format!(
                    "{} leads ({:.2} vs {:.2}): sql_safe={}, citations={:.2}, latency={}ms",
                    left.model_name,
                    left_score,
                    right_score,
                    left.sql_safe,
                    left.citation_score,
                    left.latency_ms
                ),
            )
        } else {
            (
                Some(right.model_profile_id.clone()),
                format!(
                    "{} leads ({:.2} vs {:.2}): sql_safe={}, citations={:.2}, latency={}ms",
                    right.model_name,
                    right_score,
                    left_score,
                    right.sql_safe,
                    right.citation_score,
                    right.latency_ms
                ),
            )
        };
        Self {
            prompt: prompt.into(),
            left,
            right,
            winner,
            summary,
        }
    }
}

fn score_arena_candidate(m: &ArenaProfileMetrics) -> f64 {
    let safety = if m.sql_safe { 40.0 } else { 0.0 };
    let citations = m.citation_score.clamp(0.0, 1.0) * 40.0;
    let speed = 15.0 / (1.0 + (m.latency_ms as f64 / 2000.0));
    let efficiency = 5.0 / (1.0 + (m.tool_calls as f64 / 4.0));
    safety + citations + speed + efficiency
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomWorkflow {
    pub id: String,
    pub name: String,
    pub description: String,
    pub variables: Vec<String>,
    pub prompt_template: String,
}

impl CustomWorkflow {
    pub fn render_prompt(&self, values: &BTreeMap<String, String>) -> Result<String, Vec<String>> {
        let missing: Vec<String> = self
            .variables
            .iter()
            .filter(|v| !values.contains_key(*v) || values[*v].trim().is_empty())
            .cloned()
            .collect();
        if !missing.is_empty() {
            return Err(missing);
        }
        let mut rendered = self.prompt_template.clone();
        for (key, value) in values {
            rendered = rendered.replace(&format!("{{{{{key}}}}}"), value);
        }
        Ok(rendered)
    }
}

pub fn distill_session_to_kb_markdown(session: &ChatSession, title: &str) -> String {
    let mut out = String::new();
    out.push_str(&format!("# {title}\n\n"));
    out.push_str(&format!(
        "> Distilled from AI Studio session `{}` ({})\n\n",
        session.id,
        session.persona.label_zh()
    ));
    out.push_str("## Metadata\n\n");
    out.push_str(&format!("- Source Session: `{}`\n", session.id));
    out.push_str(&format!("- Persona: `{}`\n", session.persona.id()));
    out.push_str(&format!("- Created: `{}`\n", session.created_at));
    out.push_str(&format!("- Updated: `{}`\n\n", session.updated_at));

    let questions: Vec<&str> = session
        .messages
        .iter()
        .filter(|m| m.role == "user")
        .map(|m| m.content.trim())
        .filter(|c| !c.is_empty())
        .collect();
    if !questions.is_empty() {
        out.push_str("## Key Questions\n\n");
        for q in questions {
            out.push_str(&format!("- {q}\n"));
        }
        out.push('\n');
    }

    let answers: Vec<&str> = session
        .messages
        .iter()
        .filter(|m| m.role == "assistant")
        .map(|m| m.content.trim())
        .filter(|c| !c.is_empty())
        .collect();
    if !answers.is_empty() {
        out.push_str("## Distilled Findings\n\n");
        for (idx, a) in answers.iter().enumerate() {
            out.push_str(&format!("### Finding {}\n\n{}\n\n", idx + 1, a));
        }
    }

    let mut citations = Vec::new();
    for msg in &session.messages {
        for c in &msg.citations {
            citations.push(c);
        }
    }
    if !citations.is_empty() {
        out.push_str("## Evidence Citations\n\n");
        for c in citations {
            let mark = if c.verified { "verified" } else { "unverified" };
            out.push_str(&format!(
                "- [{}] `{}` (`{}`): {}\n",
                mark, c.label, c.target, c.excerpt
            ));
        }
        out.push('\n');
    }

    let mut diffs = Vec::new();
    for msg in &session.messages {
        for d in &msg.diff_cards {
            diffs.push(d);
        }
    }
    if !diffs.is_empty() {
        out.push_str("## Proposed Model Changes\n\n");
        for d in diffs {
            out.push_str(&format!(
                "- `{}` ({:?}): {}\n",
                d.file_path, d.status, d.summary
            ));
        }
        out.push('\n');
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::{ChatMessage, GroundedCitation};

    #[test]
    fn execution_plan_transitions_pause_and_resume() {
        let mut plan =
            ExecutionPlan::for_slash_command("p1", "/explain-table dwd_orders").expect("plan");
        assert_eq!(plan.steps.len(), 4);
        assert_eq!(plan.next_pending_index(), Some(0));

        plan.pause();
        assert_eq!(plan.next_pending_index(), None);
        plan.resume();
        assert_eq!(plan.next_pending_index(), Some(0));

        assert!(plan.transition_step(0, StepStatus::Running, None));
        assert_eq!(plan.active_step, Some(0));
        assert!(plan.transition_step(0, StepStatus::Done, Some("ok".to_string())));
        assert_eq!(plan.active_step, None);
        assert!((plan.progress_ratio() - 0.25).abs() < 1e-6);

        for i in 1..plan.steps.len() {
            plan.transition_step(i, StepStatus::Skipped, None);
        }
        assert!(plan.is_complete());
        assert!((plan.progress_ratio() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn governance_council_has_four_specialists() {
        let steps = build_governance_council_plan("dwd_orders_di");
        assert_eq!(steps.len(), 4);
        assert_eq!(steps[0].persona, AiPersona::WarehouseArchitect);
        assert_eq!(steps[1].persona, AiPersona::SecurityOfficer);
        assert_eq!(steps[2].persona, AiPersona::DbaAdvisor);
        assert_eq!(steps[3].persona, AiPersona::GovernanceExpert);
    }

    #[test]
    fn arena_comparison_and_custom_workflow_work() {
        let left = ArenaProfileMetrics {
            model_profile_id: "m_local".to_string(),
            model_name: "LocalQwen".to_string(),
            latency_ms: 900,
            tool_calls: 2,
            sql_safe: true,
            citation_score: 0.95,
            answer_preview: "grounded".to_string(),
        };
        let right = ArenaProfileMetrics {
            model_profile_id: "m_fast".to_string(),
            model_name: "FastCloud".to_string(),
            latency_ms: 400,
            tool_calls: 5,
            sql_safe: false,
            citation_score: 0.5,
            answer_preview: "unsafe".to_string(),
        };
        let cmp = ArenaComparison::compare("draft gmv sql", left, right);
        assert_eq!(cmp.winner.as_deref(), Some("m_local"));

        let wf = CustomWorkflow {
            id: "wf1".to_string(),
            name: "Metric Audit".to_string(),
            description: "Audit a metric".to_string(),
            variables: vec!["metric".to_string(), "domain".to_string()],
            prompt_template: "Audit {{metric}} in domain {{domain}}".to_string(),
        };
        let mut vals = BTreeMap::new();
        vals.insert("metric".to_string(), "gmv".to_string());
        assert_eq!(wf.render_prompt(&vals), Err(vec!["domain".to_string()]));
        vals.insert("domain".to_string(), "trade".to_string());
        assert_eq!(
            wf.render_prompt(&vals).unwrap(),
            "Audit gmv in domain trade"
        );
    }

    #[test]
    fn distill_session_produces_kb_markdown() {
        let mut s = ChatSession::create(
            "sess_9",
            "GMV Audit",
            AiPersona::GovernanceExpert,
            "2026-02-01T10:00:00Z",
        );
        s.append(ChatMessage::simple(
            "u1",
            "user",
            "What defines net GMV?",
            "2026-02-01T10:01:00Z",
        ));
        let mut ans = ChatMessage::simple(
            "a1",
            "assistant",
            "Net GMV excludes refunded orders.",
            "2026-02-01T10:02:00Z",
        );
        ans.citations.push(GroundedCitation {
            kind: "metric".to_string(),
            label: "net_gmv".to_string(),
            target: "metrics/trade.yaml".to_string(),
            excerpt: "sum(amount - refund)".to_string(),
            verified: true,
        });
        s.append(ans);

        let kb = distill_session_to_kb_markdown(&s, "Net GMV Runbook");
        assert!(kb.contains("# Net GMV Runbook"));
        assert!(kb.contains("What defines net GMV?"));
        assert!(kb.contains("Net GMV excludes refunded orders."));
        assert!(kb.contains("[verified] `net_gmv`"));
    }
}
