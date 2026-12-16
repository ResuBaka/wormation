use crate::{DbError, Result, Uuid};
use serde_json::Value;
use wormation_ai::{SkillBinding, skill_bindings};

pub async fn resolve(
    db: impl sqlx::PgExecutor<'_>,
    tenant: Uuid,
    binding: &SkillBinding,
    body: bool,
) -> Result<Value> {
    let id: Uuid = binding.id.parse().map_err(|_| DbError::InvalidSkill)?;
    let aliases: Vec<_> = binding.bindings.keys().cloned().collect();
    sqlx::query_scalar(
        "SELECT jsonb_strip_nulls(jsonb_build_object('id',id,'name',name,'revision',revision,
          'description',description,'instructions',CASE WHEN $4 THEN instructions END))
         FROM agent_skills WHERE tenant_id=$1 AND id=$2 AND revision>0
         AND aliases @> $3::text[] AND aliases <@ $3::text[]",
    )
    .bind(tenant)
    .bind(id)
    .bind(aliases)
    .bind(body)
    .fetch_optional(db)
    .await?
    .ok_or(DbError::InvalidSkill)
}

pub async fn validate(
    db: &mut sqlx::PgConnection,
    tenant: Uuid,
    definition: &wormation_engine::FlowDefinition,
) -> Result<()> {
    validate_nodes(db, tenant, &definition.nodes).await
}

pub async fn validate_nodes<'a>(
    db: &mut sqlx::PgConnection,
    tenant: Uuid,
    nodes: impl IntoIterator<Item = &'a wormation_engine::Node>,
) -> Result<()> {
    let mut bindings = Vec::new();
    for node in nodes.into_iter().filter(|n| n.kind == "ai.agent") {
        bindings.extend(skill_bindings(&node.config["skills"]).map_err(|_| DbError::InvalidSkill)?);
    }
    if bindings.is_empty() {
        return Ok(());
    }
    // Validate all pins in one round trip, without loading the procedures.
    let pins: Vec<_> = bindings
        .iter()
        .map(|binding| {
            let id: Uuid = binding.id.parse().map_err(|_| DbError::InvalidSkill)?;
            Ok(serde_json::json!({"id":id,"aliases":binding.bindings.keys().collect::<Vec<_>>()}))
        })
        .collect::<Result<_>>()?;
    let missing: bool = sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM jsonb_to_recordset($2::jsonb) AS pin(id uuid, aliases text[])
            LEFT JOIN agent_skills s ON s.tenant_id=$1 AND s.id=pin.id AND s.revision>0
              AND s.aliases @> pin.aliases AND s.aliases <@ pin.aliases
            WHERE s.id IS NULL
        )",
    )
    .bind(tenant)
    .bind(sqlx::types::Json(pins))
    .fetch_one(db)
    .await?;
    if missing {
        return Err(DbError::InvalidSkill);
    }
    Ok(())
}
