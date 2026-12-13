use tonic::Status;
use wormation_app::trigger_samples::Caller;
use wormation_auth::{Principal, Scope};
use wormation_db::trigger_samples::Sample;

use super::pb;

pub(super) fn caller(principal: &Principal) -> Result<Caller, Status> {
    let actor = principal
        .api_token
        .as_ref()
        .map(|token| token.id)
        .or(principal.user_id)
        .ok_or_else(|| Status::unauthenticated("a session or API token is required"))?;
    Ok(Caller {
        tenant: principal.tenant_id,
        actor,
        can_test: principal.allows(Scope::FlowsWrite) && principal.allows(Scope::RunsExecute),
        can_use_credentials: principal.allows(Scope::CredentialsRead),
        can_read_runs: principal.allows(Scope::RunsRead),
    })
}

pub(super) fn into_pb(sample: Sample) -> pb::TriggerSample {
    pb::TriggerSample {
        id: sample.id.to_string(),
        status: sample.status,
        source: sample.source,
        input_json: sample.input.map(|input| input.0.to_string()),
        original_input: sample.original_input,
        captured_at: sample.captured_at.to_rfc3339(),
        expires_at: sample.expires_at.to_rfc3339(),
    }
}
