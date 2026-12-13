use std::time::Duration;

use chrono::{DateTime, FixedOffset, TimeDelta};
use clap::{Parser, Subcommand, ValueEnum, value_parser};
use uuid::Uuid;
use wormation_api_proto::ListExecutionsRequest;

use crate::Failure;

#[derive(Parser)]
#[command(version, about = "Operate Wormation from the terminal")]
pub struct Args {
    /// Public Admin UI or API origin (HTTP is allowed only on loopback).
    #[arg(long, global = true, env = "WORMATION_URL", hide_env_values = true)]
    pub url: Option<String>,

    /// Network deadline in seconds.
    #[arg(long, global = true, default_value_t = 10, value_parser = value_parser!(u64).range(1..=3600))]
    timeout: u64,

    #[arg(long, global = true, value_enum, default_value = "text")]
    pub output: Format,

    /// Refuse to operate in a different tenant.
    #[arg(long, global = true)]
    pub expect_tenant: Option<Uuid>,

    /// Local sign-in email, required for tenant and user commands.
    #[arg(long, global = true, value_parser = email)]
    pub login_email: Option<String>,

    #[command(subcommand)]
    pub command: Command,
}

impl Args {
    pub fn deadline(&self) -> Duration {
        Duration::from_secs(self.timeout)
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Format {
    Text,
    Json,
}

#[derive(Subcommand)]
pub enum Command {
    /// Check public API and optional backend endpoints.
    System {
        #[command(subcommand)]
        command: System,
    },
    /// Show the authenticated identity and active tenant.
    Whoami,
    /// Find and check workflows.
    Flow {
        #[command(subcommand)]
        command: Flow,
    },
    /// List executions and inspect failed steps.
    Run {
        #[command(subcommand)]
        command: Run,
    },
    /// List tenant memberships or administer installation tenants.
    Tenant {
        #[command(subcommand)]
        command: Tenant,
    },
    /// Administer memberships in a specific tenant.
    User {
        #[command(subcommand)]
        command: User,
        /// Target tenant UUID.
        #[arg(long, global = true)]
        tenant: Option<Uuid>,
    },
}

#[derive(Subcommand)]
pub enum System {
    /// Check public gRPC-Web, and optionally /healthz and /readyz.
    Doctor {
        /// Explicit backend origin for unauthenticated HTTP probes.
        #[arg(long)]
        probe_url: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum Flow {
    /// Search this tenant's workflow names or UUIDs.
    Find {
        #[arg(value_parser = search)]
        query: String,
    },
    /// List a page of published workflow health summaries.
    Health {
        #[arg(long, default_value_t = 8, value_parser = value_parser!(u32).range(1..=12))]
        limit: u32,
        /// Continue from the previous page's next_after.
        #[arg(long, value_name = "FLOW_ID")]
        after: Option<Uuid>,
    },
}

#[derive(Subcommand)]
pub enum Run {
    /// List one page of recent executions.
    List(RunList),
    /// Inspect one execution and its failed steps.
    Inspect {
        run_id: Uuid,
        /// Include server-returned error text, which can contain runtime data.
        #[arg(long)]
        show_errors: bool,
    },
}

#[derive(clap::Args)]
pub struct RunList {
    #[arg(long, value_name = "FLOW_ID")]
    flow: Option<Uuid>,
    #[arg(long, value_enum)]
    status: Option<RunStatus>,
    #[arg(long, value_parser = source)]
    source: Option<String>,
    #[arg(long, requires = "to", value_name = "TIME")]
    from: Option<DateTime<FixedOffset>>,
    #[arg(long, requires = "from", value_name = "TIME")]
    to: Option<DateTime<FixedOffset>>,
    #[arg(long, default_value_t = 20, value_parser = value_parser!(u32).range(1..=100))]
    limit: u32,
    /// Opaque continuation from a previous page with the same filters and bounds.
    #[arg(long, value_parser = cursor)]
    cursor: Option<String>,
}

impl RunList {
    pub fn request(&self) -> Result<ListExecutionsRequest, Failure> {
        if let (Some(from), Some(to)) = (self.from, self.to)
            && (from >= to || to - from > TimeDelta::days(31))
        {
            return Err(Failure::Input(
                "provide an increasing time window of at most 31 days",
            ));
        }
        Ok(ListExecutionsRequest {
            flow_id: self.flow.map(|id| id.to_string()).unwrap_or_default(),
            status: self
                .status
                .map(|status| status.as_str().to_owned())
                .unwrap_or_default(),
            source: self.source.clone().unwrap_or_default(),
            from: self.from.map(|time| time.to_rfc3339()).unwrap_or_default(),
            to: self.to.map(|time| time.to_rfc3339()).unwrap_or_default(),
            cursor: self.cursor.clone().unwrap_or_default(),
            limit: self.limit,
        })
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum RunStatus {
    Queued,
    Running,
    Waiting,
    Succeeded,
    Failed,
    Cancelled,
}

impl RunStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Waiting => "waiting",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

#[derive(Subcommand)]
pub enum Tenant {
    /// List your memberships, or all installation tenants as an installation administrator.
    List {
        #[arg(long)]
        all: bool,
    },
    /// Create a tenant and become its owner.
    Create {
        #[arg(value_parser = slug)]
        slug: String,
        #[arg(long, value_parser = tenant_name)]
        name: String,
    },
}

#[derive(Subcommand)]
pub enum User {
    /// List the selected tenant's members.
    List,
    /// Create a seven-day invitation and return its redemption link.
    Invite {
        #[arg(value_parser = email)]
        email: String,
        #[arg(long, value_parser = invitation_role)]
        role: String,
    },
    /// Change an existing member's role.
    SetRole {
        user_id: Uuid,
        #[arg(long, value_enum)]
        role: Role,
    },
    /// Remove a user's membership in the selected tenant.
    Remove {
        user_id: Uuid,
        /// Confirm this membership removal.
        #[arg(long, required = true, action = clap::ArgAction::SetTrue)]
        yes: bool,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Role {
    Viewer,
    Operator,
    Editor,
    Admin,
    Owner,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Viewer => "viewer",
            Self::Operator => "operator",
            Self::Editor => "editor",
            Self::Admin => "admin",
            Self::Owner => "owner",
        }
    }
}

fn invitation_role(role: &str) -> Result<String, &'static str> {
    match Role::from_str(role, false) {
        Ok(role @ (Role::Viewer | Role::Operator | Role::Editor | Role::Admin)) => {
            Ok(role.as_str().into())
        }
        _ => Err("choose viewer, operator, editor, or admin"),
    }
}

fn email(input: &str) -> Result<String, &'static str> {
    let value = input.trim();
    if value.contains('@')
        && value.len() <= 254
        && !value.contains(|ch: char| ch.is_whitespace() || ch.is_control())
    {
        Ok(value.into())
    } else {
        Err("provide a valid email address")
    }
}

fn search(input: &str) -> Result<String, &'static str> {
    let value = input.trim();
    if value.chars().count() >= 2 && value.len() <= 160 && !value.contains('\0') {
        Ok(value.into())
    } else {
        Err("provide at least two characters and at most 160 UTF-8 bytes")
    }
}

fn source(input: &str) -> Result<String, &'static str> {
    if (1..=64).contains(&input.len())
        && input.bytes().all(|ch| {
            ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, b'-' | b'_' | b'.')
        })
    {
        Ok(input.into())
    } else {
        Err("provide an execution source such as manual, webhook, or cron")
    }
}

fn cursor(input: &str) -> Result<String, &'static str> {
    if (1..=1024).contains(&input.len())
        && input
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'_' | b'-'))
    {
        Ok(input.into())
    } else {
        Err("provide a next_cursor returned by run list")
    }
}

fn slug(input: &str) -> Result<String, &'static str> {
    if (1..=63).contains(&input.len())
        && input
            .bytes()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == b'-')
        && !input.starts_with('-')
        && !input.ends_with('-')
    {
        Ok(input.into())
    } else {
        Err("provide a 1–63 character lowercase slug without a leading or trailing hyphen")
    }
}

fn tenant_name(input: &str) -> Result<String, &'static str> {
    let value = input.trim();
    if (1..=120).contains(&value.len()) && !value.contains('\0') {
        Ok(value.into())
    } else {
        Err("provide a tenant name of 1–120 UTF-8 bytes")
    }
}
