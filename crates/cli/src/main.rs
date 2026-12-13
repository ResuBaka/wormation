mod args;
mod commands;
mod http;
mod report;

use std::io::Write;
use std::{env, fmt, io, process::ExitCode};

use clap::Parser;
use tonic::{Code, Status};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    args::{Args, Command, Run, System},
    http::{Http, Origin, status_message},
    report::Output,
};

enum Failure {
    Input(&'static str),
    Request(&'static str),
    Rpc(Code),
    TenantMismatch { expected: Uuid, actual: Uuid },
    CreateTimeout(String),
}

impl Failure {
    fn exit_code(&self) -> u8 {
        match self {
            Self::Input(_) => 2,
            Self::Rpc(Code::Unauthenticated | Code::PermissionDenied)
            | Self::TenantMismatch { .. } => 3,
            _ => 1,
        }
    }
}

impl From<Status> for Failure {
    fn from(status: Status) -> Self {
        // Server diagnostics can include input or runtime data. Use the code
        // rather than printing arbitrary upstream messages.
        Self::Rpc(status.code())
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Input(message) | Self::Request(message) => out.write_str(message),
            Self::Rpc(code) => out.write_str(status_message(*code)),
            Self::TenantMismatch { expected, actual } => {
                write!(out, "expected tenant {expected}, found {actual}")
            }
            Self::CreateTimeout(slug) => write!(
                out,
                "tenant creation for '{slug}' timed out; check 'tenant list --all' before retrying",
            ),
        }
    }
}

type Result<T> = std::result::Result<T, Failure>;

#[tokio::main]
async fn main() -> ExitCode {
    let args = match Args::try_parse() {
        Ok(args) => args,
        Err(error) => {
            let code = if error.use_stderr() { 2 } else { 0 };
            let _ = error.print();
            return ExitCode::from(code);
        }
    };
    match run(&args).await {
        Ok((result, token)) => {
            let code = u8::from(result.failed());
            let mut out = io::BufWriter::new(io::stdout().lock());
            if result
                .write(&mut out, args.output, token.as_deref().map(String::as_str))
                .and_then(|_| out.flush())
                .is_err()
            {
                eprintln!("wormationctl: could not write the result");
                return ExitCode::FAILURE;
            }
            ExitCode::from(code)
        }
        Err(error) => {
            eprintln!("wormationctl: {error}");
            ExitCode::from(error.exit_code())
        }
    }
}

async fn run(args: &Args) -> Result<(Output, Option<Zeroizing<String>>)> {
    let origin: Origin = args
        .url
        .as_deref()
        .ok_or(Failure::Input("provide --url or WORMATION_URL"))?
        .parse()
        .map_err(Failure::Input)?;
    let timeout = args.deadline();
    match &args.command {
        Command::System {
            command: System::Doctor { probe_url },
        } => {
            let probe = probe_url
                .as_deref()
                .map(str::parse)
                .transpose()
                .map_err(Failure::Input)?;
            let http = Http::new(origin, timeout)?;
            Ok((commands::doctor(&http, probe.as_ref()).await, None))
        }
        Command::Tenant { .. } | Command::User { .. } => {
            let email = args.login_email.as_deref().ok_or(Failure::Input(
                "provide --login-email for tenant and user commands",
            ))?;
            if let Command::User { tenant, .. } = args.command {
                let tenant = tenant.ok_or(Failure::Input("provide --tenant for user commands"))?;
                commands::require_tenant(tenant, args.expect_tenant)?;
            }
            let password =
                Zeroizing::new(rpassword::prompt_password("Wormation password: ").map_err(
                    |_| Failure::Input("a terminal is required to prompt for the local password"),
                )?);
            let http = Http::new(origin.clone(), timeout)?;
            let (session, login_user) = commands::login(&http, email, password).await?;
            let result = commands::admin(&http, &origin, &session, login_user, args).await;
            if let Err(error) = commands::logout(&http.cleanup(), &session).await {
                eprintln!("wormationctl: logout: {error}");
            }
            result.map(|output| (output, Some(session)))
        }
        command => {
            let list = match command {
                Command::Run {
                    command: Run::List(list),
                } => Some(list.request()?),
                _ => None,
            };
            let token = Zeroizing::new(
                env::var("WORMATION_API_TOKEN")
                    .ok()
                    .filter(|value| !value.is_empty())
                    .ok_or(Failure::Input("set WORMATION_API_TOKEN for this command"))?,
            );
            let http = Http::new(origin, timeout)?;
            let output = commands::read(&http, &token, args.expect_tenant, command, list).await?;
            Ok((output, Some(token)))
        }
    }
}
