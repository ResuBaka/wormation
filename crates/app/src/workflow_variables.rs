use crate::{Error, Result};
use serde_json::Value;
use wormation_db::{
    PgPool, Uuid,
    workflow_variables::{self as store, Metadata, Owner},
};
use wormation_engine::state::{Condition, Variable};

fn error(e: store::Error) -> Error {
    match e {
        store::Error::Missing => Error::NotFound("flow"),
        store::Error::Conflict => Error::Conflict("state.conflict: the variable changed"),
        store::Error::Storage(_) => Error::Invalid("state.storage: storage unavailable".into()),
        _ => Error::Invalid(e.to_string()),
    }
}

pub fn owner(tenant: Uuid, flow: Option<Uuid>, live: bool, admin: bool) -> Result<Owner> {
    if flow.is_none() && !admin {
        return Err(Error::Permission("tenant variables require admin access"));
    }
    Ok(Owner {
        tenant,
        flow,
        manual: !live,
    })
}

pub async fn list(
    pool: &PgPool,
    owner: Owner,
    search: &str,
    after: &str,
    limit: u32,
) -> Result<(Vec<Metadata>, Option<String>)> {
    if search.len() > 256 || after.len() > 64 {
        return Err(Error::Invalid("invalid variable search or cursor".into()));
    }
    let limit = if limit == 0 { 50 } else { limit.min(100) } as usize;
    let mut entries = store::list(pool, owner, search, after, limit as i64 + 1)
        .await
        .map_err(error)?;
    let next = if entries.len() > limit {
        entries.pop();
        entries.last().map(|r| r.name.clone())
    } else {
        None
    };
    Ok((entries, next))
}

pub async fn get(pool: &PgPool, owner: Owner, name: &str) -> Result<Value> {
    store::manage(pool, owner, name, Variable::Get)
        .await
        .map_err(error)
}

pub async fn set(
    pool: &PgPool,
    owner: Owner,
    name: &str,
    value_json: &str,
    revision: &str,
) -> Result<String> {
    let value =
        serde_json::from_str(value_json).map_err(|_| Error::Invalid("enter valid JSON".into()))?;
    let condition = if revision.is_empty() {
        Condition::Absent
    } else {
        Condition::Revision(revision.into())
    };
    let result = store::manage(pool, owner, name, Variable::Set(value, condition))
        .await
        .map_err(error)?;
    Ok(result["revision"].as_str().unwrap_or_default().into())
}

pub async fn delete(pool: &PgPool, owner: Owner, name: &str, revision: &str) -> Result<()> {
    if revision.is_empty() {
        return Err(Error::Invalid("supply the current revision".into()));
    }
    store::manage(
        pool,
        owner,
        name,
        Variable::Delete(Condition::Revision(revision.into())),
    )
    .await
    .map(drop)
    .map_err(error)
}
