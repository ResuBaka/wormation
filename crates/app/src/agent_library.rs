use crate::{Error, Result};
use serde_json::{Value, json};
use wormation_db::{PgPool, Uuid};

#[derive(serde::Deserialize, schemars::JsonSchema, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Request {
    /// list, get, save (draft), publish (copy draft), archive (hide from selection).
    pub operation: String,
    pub id: String,
    pub name: String,
    pub description: String,
    pub instructions: String,
    pub aliases: Vec<String>,
    pub offset: u32,
}

impl Request {
    pub fn writes(&self) -> bool {
        !matches!(self.operation.as_str(), "get" | "list")
    }
}

fn valid_name(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

pub async fn execute(pool: &PgPool, tenant: Uuid, actor: Uuid, mut req: Request) -> Result<Value> {
    match req.operation.as_str() {
        "list" => {
            let mut rows: Vec<Value> = sqlx::query_scalar(
                "SELECT jsonb_build_object('id',id,'name',name,
                'description',description,'revision',revision,'aliases',aliases) FROM agent_skills
                WHERE tenant_id=$1 AND NOT archived ORDER BY name,revision DESC LIMIT 21 OFFSET $2",
            )
            .bind(tenant)
            .bind(i64::from(req.offset))
            .fetch_all(pool)
            .await?;
            let more = rows.len() > 20;
            rows.truncate(20);
            Ok(json!({"skills":rows,"more":more}))
        }
        "get" => {
            let id: Uuid = req
                .id
                .parse()
                .map_err(|_| Error::Invalid("invalid skill ID".into()))?;
            sqlx::query_scalar(
                "SELECT to_jsonb(s)-'tenant_id' FROM agent_skills s WHERE tenant_id=$1 AND id=$2",
            )
            .bind(tenant)
            .bind(id)
            .fetch_optional(pool)
            .await?
            .ok_or(Error::NotFound("skill"))
        }
        "save" => {
            req.aliases.sort();
            if !valid_name(&req.name)
                || req.description.trim().is_empty()
                || req.description.len() > 512
                || req.instructions.trim().is_empty()
                || req.instructions.len() > 16384
                || req.aliases.len() > 15
                || req
                    .aliases
                    .iter()
                    .any(|a| !valid_name(a) || a == "load_skill")
                || req.aliases.windows(2).any(|p| p[0] == p[1])
            {
                return Err(Error::Invalid("use a 1–64 character tool-safe name, description up to 512 bytes, instructions up to 16 KiB and up to 15 unique aliases".into()));
            }
            let id: Uuid = sqlx::query_scalar(
                "INSERT INTO agent_skills(tenant_id,name,revision,description,instructions,aliases,actor)
                VALUES ($1,$2,0,$3,$4,$5,$6) ON CONFLICT(tenant_id,name,revision) DO UPDATE SET
                description=excluded.description,instructions=excluded.instructions,aliases=excluded.aliases,
                id=excluded.id,actor=excluded.actor,updated_at=now(),archived=false RETURNING id",
            )
                .bind(tenant).bind(req.name).bind(req.description).bind(req.instructions).bind(req.aliases)
                .bind(actor.to_string()).fetch_one(pool).await?;
            Ok(json!({"id":id,"revision":0}))
        }
        "publish" => {
            let mut tx = pool.begin().await?;
            let draft = sqlx::query_scalar::<_, Uuid>(
                "SELECT id FROM agent_skills WHERE tenant_id=$1 AND name=$2
                AND revision=0 AND NOT archived FOR UPDATE",
            )
            .bind(tenant)
            .bind(&req.name)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(Error::NotFound("skill draft"))?;
            if !req.id.is_empty() && req.id != draft.to_string() {
                return Err(Error::Conflict(
                    "draft changed; review the saved draft before publishing",
                ));
            }
            let row: Value = sqlx::query_scalar(
                "INSERT INTO agent_skills(tenant_id,name,revision,description,instructions,aliases,actor)
                SELECT tenant_id,name,(SELECT max(revision)+1 FROM agent_skills WHERE tenant_id=$1 AND name=$2),
                description,instructions,aliases,$3 FROM agent_skills WHERE tenant_id=$1 AND name=$2 AND revision=0
                RETURNING jsonb_build_object('id',id,'revision',revision)",
            )
                .bind(tenant).bind(req.name).bind(actor.to_string()).fetch_one(&mut *tx).await?;
            tx.commit().await?;
            Ok(row)
        }
        "archive" => {
            let count = sqlx::query(
                "UPDATE agent_skills SET archived=true WHERE tenant_id=$1 AND name=$2 AND NOT archived",
            )
                .bind(tenant).bind(req.name).execute(pool).await?.rows_affected();
            Ok(json!({"archived":count}))
        }
        _ => Err(Error::Invalid("unknown skill operation".into())),
    }
}

// Keep the job ID private to this request. Results are never exposed via WatchCredentialJob.
pub async fn discover(pool: &PgPool, tenant: Uuid, credential: &str) -> Result<Value> {
    let credential: Uuid = credential
        .parse()
        .map_err(|_| Error::Invalid("invalid MCP credential".into()))?;
    let id = Uuid::new_v4();
    let created = sqlx::query(
        "INSERT INTO credential_jobs(tenant_id,credential_id,id,kind,status,credential_version,expires_at)
        SELECT tenant_id,id,$3,'mcp_tools','queued',updated_at,now()+interval '5 minutes'
        FROM credentials WHERE tenant_id=$1 AND id=$2 AND type='mcpServer'",
    )
        .bind(tenant).bind(credential).bind(id).execute(pool).await?;
    if created.rows_affected() == 0 {
        return Err(Error::NotFound("MCP credential"));
    }
    for _ in 0..60 {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        let (status, result, error): (String, Option<Value>, Option<String>) = sqlx::query_as(
            "SELECT j.status,j.mcp_tools,j.error FROM credential_jobs j JOIN credentials c
            ON c.tenant_id=j.tenant_id AND c.id=j.credential_id AND c.updated_at=j.credential_version
            WHERE j.tenant_id=$1 AND j.id=$2 AND j.expires_at>now()")
            .bind(tenant).bind(id).fetch_optional(pool).await?.ok_or(Error::NotFound("discovery job"))?;
        if let Some(result) = result {
            return Ok(result);
        }
        if status == "failed" {
            return Err(Error::Invalid(
                error.unwrap_or_else(|| "MCP discovery failed".into()),
            ));
        }
    }
    Err(Error::Invalid(
        "MCP discovery timed out; check the worker".into(),
    ))
}
