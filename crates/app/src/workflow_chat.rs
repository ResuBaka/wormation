use serde_json::json;
use wormation_db::{
    PgPool, RunStatus, Uuid,
    queue::{self, RunMode, Start},
    workflow_chat::{self as store, Participant, RecordTurn},
};
use wormation_engine::FlowDefinition;
use wormation_triggers::{CONVERSATION, CONVERSATION_REPLY};

use crate::{Error, Result};

fn route(definition: &FlowDefinition) -> Result<Option<(&str, &str)>> {
    let mut triggers = definition
        .nodes
        .iter()
        .filter(|n| n.kind == CONVERSATION && !n.disabled);
    let Some(trigger) = triggers.next() else {
        return Ok(None);
    };
    if triggers.next().is_some() {
        return Err(Error::Invalid(
            "keep one enabled Conversation Trigger per workflow".into(),
        ));
    }

    let mut replies = definition.nodes.iter().filter(|n| {
        n.kind == CONVERSATION_REPLY
            && !n.disabled
            && definition.path_to(&n.id).contains(trigger.id.as_str())
    });
    match (replies.next(), replies.next()) {
        (Some(reply), None) => Ok(Some((&trigger.id, &reply.id))),
        _ => Err(Error::Invalid(
            "connect the Conversation Trigger to exactly one enabled Reply to Conversation node"
                .into(),
        )),
    }
}

pub(crate) fn validate_publication(definition: &FlowDefinition) -> Result<()> {
    route(definition).map(drop)
}

pub enum Target {
    New(Uuid),
    Existing(Uuid),
}

pub async fn send(
    pool: &PgPool,
    who: Participant,
    target: Target,
    id: Uuid,
    message: &str,
) -> Result<Uuid> {
    if message.trim().is_empty() || message.len() > 8192 || message.contains('\0') {
        return Err(Error::Invalid(
            "enter a non-empty message of at most 8 KiB".into(),
        ));
    }
    let (conversation, flow) = match target {
        Target::New(flow) => (id, flow),
        Target::Existing(id) => {
            let conversation = store::conversation(pool, who, id)
                .await?
                .ok_or(Error::NotFound("conversation"))?;
            (id, conversation.flow_id)
        }
    };
    let mut tx = pool.begin().await?;
    if !store::lock_flow(&mut tx, who.tenant, flow).await? {
        return Err(Error::NotFound("chat workflow"));
    }
    if matches!(target, Target::New(_)) {
        store::create(&mut tx, who, flow, conversation).await?;
    }
    if !store::lock_conversation(&mut tx, who, flow, conversation).await? {
        return Err(Error::NotFound("conversation"));
    }
    if let Some(previous) = store::attempt(&mut tx, who.tenant, conversation, id).await? {
        if previous != message {
            return Err(Error::Conflict("the message ID was already used"));
        }
        tx.commit().await?;
        return Ok(conversation);
    }
    let turn = match store::last_turn(&mut tx, who.tenant, conversation).await? {
        Some((_, RunStatus::Queued)) => {
            return Err(Error::Conflict("wait for the workflow to finish replying"));
        }
        Some((32, _)) => {
            return Err(Error::Conflict(
                "this conversation is full; start a new one",
            ));
        }
        Some((last, _)) => last + 1,
        None => 1,
    };
    let definition = store::definition(&mut tx, who.tenant, flow)
        .await?
        .ok_or(Error::Conflict(
            "the workflow is no longer active and published",
        ))?;
    let (trigger, reply) = route(&definition.0)?.ok_or(Error::Conflict(
        "this workflow no longer accepts chat messages",
    ))?;
    let run = queue::enqueue(
        &mut *tx,
        who.tenant,
        flow,
        Start {
            node: Some(trigger),
            ..Start::new("conversation", RunMode::Trigger)
        },
        &json!({ "message": message, "conversationId": conversation }),
        None,
    )
    .await?
    .ok_or(Error::NotFound("chat workflow"))?;
    store::record(
        &mut tx,
        who.tenant,
        RecordTurn {
            conversation,
            id,
            turn,
            run,
            reply_node: reply,
            message,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(conversation)
}
