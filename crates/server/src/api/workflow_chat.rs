use tonic::{Request, Response, Status};
use wormation_app::workflow_chat::{self as app, Target};
use wormation_db::{
    RunStatus,
    workflow_chat::{self as store, PAGE_SIZE, Participant},
};

use super::{app_err, convert::time, db_err, parse_id, pb};
use crate::{AppState, auth};
use pb::workflow_chat_service_server::WorkflowChatService;

pub struct WorkflowChatApi(pub AppState);

fn participant<T>(req: &Request<T>, expected_tenant: &str) -> Result<Participant, Status> {
    let tenant = auth::tenant(req)?;
    if tenant != parse_id(expected_tenant)? {
        return Err(Status::failed_precondition("the active tenant changed"));
    }
    Ok(Participant {
        tenant,
        user: auth::session_user(req)?,
    })
}

fn conversation(row: store::Conversation) -> pb::ChatConversation {
    pb::ChatConversation {
        id: row.id.to_string(),
        flow_id: row.flow_id.to_string(),
        flow_name: row.flow_name,
        updated_at: time(Some(row.updated_at)),
    }
}

#[tonic::async_trait]
impl WorkflowChatService for WorkflowChatApi {
    async fn list_chat_workflows(
        &self,
        req: Request<pb::ListChatWorkflowsRequest>,
    ) -> Result<Response<pb::ListChatWorkflowsResponse>, Status> {
        let who = participant(&req, &req.get_ref().expected_tenant_id)?;
        let rows = store::workflows(&self.0.pool, who.tenant, req.get_ref().offset)
            .await
            .map_err(db_err)?;
        Ok(Response::new(pb::ListChatWorkflowsResponse {
            has_more: rows.len() > PAGE_SIZE,
            workflows: rows
                .into_iter()
                .take(PAGE_SIZE)
                .map(|row| pb::ChatWorkflow {
                    id: row.id.to_string(),
                    name: row.name,
                })
                .collect(),
        }))
    }

    async fn list_conversations(
        &self,
        req: Request<pb::ListConversationsRequest>,
    ) -> Result<Response<pb::ListConversationsResponse>, Status> {
        let who = participant(&req, &req.get_ref().expected_tenant_id)?;
        let rows = store::conversations(&self.0.pool, who, req.get_ref().offset)
            .await
            .map_err(db_err)?;
        Ok(Response::new(pb::ListConversationsResponse {
            has_more: rows.len() > PAGE_SIZE,
            conversations: rows.into_iter().take(PAGE_SIZE).map(conversation).collect(),
        }))
    }

    async fn get_conversation(
        &self,
        req: Request<pb::GetConversationRequest>,
    ) -> Result<Response<pb::GetConversationResponse>, Status> {
        let who = participant(&req, &req.get_ref().expected_tenant_id)?;
        let id = parse_id(&req.get_ref().conversation_id)?;
        let row = store::conversation(&self.0.pool, who, id)
            .await
            .map_err(db_err)?
            .ok_or_else(|| Status::not_found("conversation not found"))?;
        let turns = store::turns(&self.0.pool, who, id, req.get_ref().after_turn)
            .await
            .map_err(db_err)?;
        Ok(Response::new(pb::GetConversationResponse {
            conversation: Some(conversation(row)),
            turns: turns
                .into_iter()
                .map(|turn| {
                    let status = match turn.status {
                        RunStatus::Succeeded => pb::ChatTurnStatus::Replied,
                        RunStatus::Failed => pb::ChatTurnStatus::Failed,
                        RunStatus::Cancelled => pb::ChatTurnStatus::Cancelled,
                        _ => pb::ChatTurnStatus::Pending,
                    };
                    pb::ChatTurn {
                        id: turn.id.to_string(),
                        number: turn.turn as u32,
                        message: turn.message,
                        reply: turn.reply.unwrap_or_default(),
                        status: status.into(),
                        created_at: time(Some(turn.created_at)),
                    }
                })
                .collect(),
        }))
    }

    async fn send_chat_message(
        &self,
        req: Request<pb::SendChatMessageRequest>,
    ) -> Result<Response<pb::SendChatMessageResponse>, Status> {
        let who = participant(&req, &req.get_ref().expected_tenant_id)?;
        let input = req.into_inner();
        let target = match input.target {
            Some(pb::send_chat_message_request::Target::WorkflowId(id)) => {
                Target::New(parse_id(&id)?)
            }
            Some(pb::send_chat_message_request::Target::ConversationId(id)) => {
                Target::Existing(parse_id(&id)?)
            }
            None => {
                return Err(Status::invalid_argument(
                    "select a workflow or conversation",
                ));
            }
        };
        let id = app::send(
            &self.0.pool,
            who,
            target,
            parse_id(&input.message_id)?,
            &input.message,
        )
        .await
        .map_err(app_err)?;
        Ok(Response::new(pb::SendChatMessageResponse {
            conversation_id: id.to_string(),
        }))
    }

    async fn delete_conversation(
        &self,
        req: Request<pb::DeleteConversationRequest>,
    ) -> Result<Response<pb::DeleteConversationResponse>, Status> {
        let who = participant(&req, &req.get_ref().expected_tenant_id)?;
        let id = parse_id(&req.get_ref().conversation_id)?;
        if !store::delete(&self.0.pool, who, id).await.map_err(db_err)? {
            return Err(Status::not_found("conversation not found"));
        }
        Ok(Response::new(pb::DeleteConversationResponse {}))
    }
}
