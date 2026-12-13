use std::{fmt, io};

use serde::Serialize;

use crate::args::Format;

#[derive(Serialize)]
#[serde(untagged)]
pub enum Output {
    Doctor(Doctor),
    Identity(Identity),
    FoundFlows(FoundFlows),
    Fleet(Fleet),
    Executions(Executions),
    Run(Run),
    Tenants(Tenants),
    Tenant(Tenant),
    Members(Members),
    Invitation(Invitation),
    Membership(Membership),
}

#[derive(Serialize)]
pub struct Doctor {
    pub grpc_web: Check,
    pub liveness: Check,
    pub readiness: Check,
}

#[derive(Serialize)]
pub struct Check {
    status: CheckStatus,
    reason: Option<&'static str>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum CheckStatus {
    Passed,
    Failed,
    NotChecked,
}

impl Check {
    pub fn from(result: Result<(), &'static str>) -> Self {
        match result {
            Ok(()) => Self {
                status: CheckStatus::Passed,
                reason: None,
            },
            Err(reason) => Self {
                status: CheckStatus::Failed,
                reason: Some(reason),
            },
        }
    }

    pub fn not_checked() -> Self {
        Self {
            status: CheckStatus::NotChecked,
            reason: None,
        }
    }
}

impl fmt::Display for Check {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let status = match self.status {
            CheckStatus::Passed => "passed",
            CheckStatus::Failed => "failed",
            CheckStatus::NotChecked => "not checked",
        };
        write!(out, "{status}")?;
        if let Some(reason) = self.reason {
            write!(out, " ({reason})")?;
        }
        Ok(())
    }
}

#[derive(Serialize)]
pub struct Identity {
    pub tenant_id: String,
    pub user_id: Option<String>,
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub role: Option<String>,
    pub installation_admin: bool,
}

#[derive(Serialize)]
pub struct FoundFlows {
    pub flows: Vec<FoundFlow>,
    pub has_more: bool,
}

#[derive(Serialize)]
pub struct FoundFlow {
    pub id: String,
    pub name: String,
    pub folder_path: Vec<String>,
}

#[derive(Serialize)]
pub struct Fleet {
    pub flows: Vec<PublishedFlow>,
    pub next_after: Option<String>,
}

#[derive(Serialize)]
pub struct PublishedFlow {
    pub id: String,
    pub name: String,
    pub active: bool,
    pub version: i64,
    pub last_run_status: Option<String>,
    pub trigger_issues: u32,
    pub dependency_issues: u32,
}

#[derive(Serialize)]
pub struct Executions {
    pub from: String,
    pub to: String,
    pub executions: Vec<Execution>,
    pub next_cursor: Option<String>,
}

#[derive(Serialize)]
pub struct Execution {
    pub id: String,
    pub flow_id: String,
    pub flow_name: String,
    pub status: String,
    pub source: String,
    pub created_at: String,
    pub elapsed_seconds: Option<f64>,
    pub trigger_node_id: Option<String>,
    pub trigger_node_name: Option<String>,
    pub trigger_node_type: Option<String>,
    pub retry: bool,
}

#[derive(Serialize)]
pub struct Run {
    pub id: String,
    pub flow_id: String,
    pub status: String,
    pub created_at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub attempts: i32,
    pub node_details_available: bool,
    pub failed_nodes: Vec<FailedNode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Serialize)]
pub struct FailedNode {
    pub id: String,
    pub name: Option<String>,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub attempts: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Serialize)]
pub struct Tenants {
    pub tenants: Vec<Tenant>,
}

#[derive(Serialize)]
pub struct Tenant {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub can_switch: Option<bool>,
}

#[derive(Serialize)]
pub struct Members {
    pub tenant_id: String,
    pub members: Vec<Member>,
}

#[derive(Serialize)]
pub struct Member {
    pub id: String,
    pub email: String,
    pub display_name: String,
    pub role: String,
}

#[derive(Serialize)]
pub struct Invitation {
    pub tenant_id: String,
    pub email: String,
    pub role: String,
    pub invitation_url: String,
}

#[derive(Serialize)]
pub struct Membership {
    pub tenant_id: String,
    pub user_id: String,
    pub role: Option<String>,
    pub removed: bool,
}

pub fn some(value: String) -> Option<String> {
    (!value.is_empty()).then_some(value)
}

fn visible(input: &str) -> String {
    let mut safe = String::new();
    for ch in input.chars() {
        if ch.is_control() {
            safe.extend(ch.escape_default());
        } else {
            safe.push(ch);
        }
    }
    safe
}

fn optional(value: Option<&str>) -> String {
    value.map_or_else(|| "—".into(), visible)
}

fn redact(value: &mut serde_json::Value, secret: &str) {
    match value {
        serde_json::Value::String(value) => *value = value.replace(secret, "[redacted]"),
        serde_json::Value::Array(items) => items.iter_mut().for_each(|item| redact(item, secret)),
        serde_json::Value::Object(fields) => {
            fields.values_mut().for_each(|item| redact(item, secret))
        }
        _ => {}
    }
}

impl Output {
    pub fn failed(&self) -> bool {
        match self {
            Self::Doctor(report) => [&report.grpc_web, &report.liveness, &report.readiness]
                .iter()
                .any(|check| matches!(check.status, CheckStatus::Failed)),
            _ => false,
        }
    }

    pub fn write(
        &self,
        mut out: impl io::Write,
        format: Format,
        token: Option<&str>,
    ) -> io::Result<()> {
        match format {
            Format::Text => {
                let mut text = self.to_string();
                if let Some(token) = token {
                    text = text.replace(token, "[redacted]");
                    // Also redact after terminal escaping if a bearer value contained controls.
                    text = text.replace(&visible(token), "[redacted]");
                }
                out.write_all(text.as_bytes())
            }
            Format::Json => {
                let mut fields = serde_json::to_value(self)?;
                if let Some(token) = token {
                    redact(&mut fields, token);
                }
                let json = serde_json::to_string(&fields)?;
                // JSON already escapes ASCII controls. Escape C1 and DEL so
                // displaying JSON on a terminal is safe without changing values.
                for ch in json.chars() {
                    if ch.is_control() {
                        write!(out, "\\u{:04x}", ch as u32)?;
                    } else {
                        write!(out, "{ch}")?;
                    }
                }
                writeln!(out)
            }
        }
    }
}

impl fmt::Display for Output {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Doctor(report) => {
                writeln!(out, "Public gRPC-Web: {}", report.grpc_web)?;
                writeln!(out, "HTTP liveness:   {}", report.liveness)?;
                writeln!(out, "Postgres ready:  {}", report.readiness)
            }
            Self::Identity(identity) => {
                writeln!(out, "Tenant: {}", visible(&identity.tenant_id))?;
                writeln!(out, "User:   {}", optional(identity.user_id.as_deref()))?;
                writeln!(out, "Email:  {}", optional(identity.email.as_deref()))?;
                writeln!(
                    out,
                    "Name:   {}",
                    optional(identity.display_name.as_deref())
                )?;
                writeln!(out, "Role:   {}", optional(identity.role.as_deref()))?;
                writeln!(
                    out,
                    "Installation administrator: {}",
                    identity.installation_admin
                )
            }
            Self::FoundFlows(result) => {
                if result.flows.is_empty() {
                    writeln!(out, "No matching flows.")?;
                }
                for flow in &result.flows {
                    let path = if flow.folder_path.is_empty() {
                        "Unfiled".into()
                    } else {
                        flow.folder_path.join(" / ")
                    };
                    writeln!(
                        out,
                        "{}\t{}\t{}",
                        visible(&flow.id),
                        visible(&flow.name),
                        visible(&path)
                    )?;
                }
                if result.has_more {
                    writeln!(out, "More flows match; narrow the query.")?;
                }
                Ok(())
            }
            Self::Fleet(result) => {
                if result.flows.is_empty() {
                    writeln!(out, "No published flows on this page.")?;
                }
                for flow in &result.flows {
                    writeln!(
                        out,
                        "{}\t{}\tv{}\t{}\tlast run: {}\t{} trigger issues, {} dependency issues",
                        visible(&flow.id),
                        visible(&flow.name),
                        flow.version,
                        if flow.active { "active" } else { "inactive" },
                        optional(flow.last_run_status.as_deref()),
                        flow.trigger_issues,
                        flow.dependency_issues,
                    )?;
                }
                if let Some(after) = &result.next_after {
                    writeln!(out, "Next page: --after {}", visible(after))?;
                }
                Ok(())
            }
            Self::Executions(page) => {
                writeln!(
                    out,
                    "Window: {} to {} (exclusive)",
                    visible(&page.from),
                    visible(&page.to)
                )?;
                if page.executions.is_empty() {
                    writeln!(out, "No matching executions.")?;
                }
                for run in &page.executions {
                    writeln!(
                        out,
                        "{}\t{}\t{}\t{}\t{}",
                        visible(&run.id),
                        visible(&run.status),
                        visible(&run.source),
                        visible(&run.created_at),
                        visible(&run.flow_name),
                    )?;
                }
                if let Some(cursor) = &page.next_cursor {
                    writeln!(out, "Next page: --cursor {}", visible(cursor))?;
                }
                Ok(())
            }
            Self::Run(run) => {
                writeln!(out, "Run:      {}", visible(&run.id))?;
                writeln!(out, "Flow:     {}", visible(&run.flow_id))?;
                writeln!(out, "Status:   {}", visible(&run.status))?;
                writeln!(out, "Attempts: {}", run.attempts)?;
                writeln!(out, "Created:  {}", visible(&run.created_at))?;
                writeln!(out, "Started:  {}", optional(run.started_at.as_deref()))?;
                writeln!(out, "Finished: {}", optional(run.finished_at.as_deref()))?;
                if let Some(error) = &run.error {
                    writeln!(out, "Error: {}", visible(error))?;
                }
                if !run.node_details_available {
                    writeln!(out, "Node details are unavailable for this run.")?;
                }
                for node in &run.failed_nodes {
                    writeln!(
                        out,
                        "Failed node: {}\t{}\t{} attempts",
                        visible(&node.id),
                        optional(node.name.as_deref()),
                        node.attempts,
                    )?;
                    if let Some(error) = &node.error {
                        writeln!(out, "  {}", visible(error))?;
                    }
                }
                Ok(())
            }
            Self::Tenants(result) => {
                if result.tenants.is_empty() {
                    writeln!(out, "No tenants.")?;
                }
                for tenant in &result.tenants {
                    tenant_line(out, tenant)?;
                }
                Ok(())
            }
            Self::Tenant(tenant) => tenant_line(out, tenant),
            Self::Members(result) => {
                writeln!(out, "Tenant: {}", visible(&result.tenant_id))?;
                if result.members.is_empty() {
                    writeln!(out, "No members.")?;
                }
                for member in &result.members {
                    writeln!(
                        out,
                        "{}\t{}\t{}\t{}",
                        visible(&member.id),
                        visible(&member.display_name),
                        visible(&member.email),
                        visible(&member.role)
                    )?;
                }
                Ok(())
            }
            Self::Invitation(invite) => {
                writeln!(out, "Tenant: {}", visible(&invite.tenant_id))?;
                writeln!(
                    out,
                    "Invitation for {} ({}):",
                    visible(&invite.email),
                    visible(&invite.role)
                )?;
                writeln!(out, "{}", visible(&invite.invitation_url))
            }
            Self::Membership(membership) => {
                writeln!(out, "Tenant: {}", visible(&membership.tenant_id))?;
                if membership.removed {
                    writeln!(
                        out,
                        "Removed membership for {}",
                        visible(&membership.user_id)
                    )
                } else {
                    writeln!(
                        out,
                        "{} is now {}",
                        visible(&membership.user_id),
                        optional(membership.role.as_deref())
                    )
                }
            }
        }
    }
}

fn tenant_line(out: &mut fmt::Formatter<'_>, tenant: &Tenant) -> fmt::Result {
    write!(
        out,
        "{}\t{}\t{}\t{}",
        visible(&tenant.id),
        visible(&tenant.slug),
        visible(&tenant.name),
        optional(tenant.role.as_deref())
    )?;
    if let Some(can_switch) = tenant.can_switch {
        write!(out, "\tcan switch: {can_switch}")?;
    }
    writeln!(out)
}
