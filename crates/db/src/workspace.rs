use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Transaction};
use wormation_engine::workspace::{
    Action, MAX_FILE_BYTES, MAX_FILES, MAX_WORKSPACE_BYTES, Path, WriteFile,
};

use crate::{Uuid, queue::Claim};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(&'static str),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow)]
pub struct File {
    pub path: String,
    pub id: Uuid,
    pub size: i64,
}

pub async fn files<'e>(
    db: impl sqlx::PgExecutor<'e>,
    tenant: Uuid,
    run: Uuid,
) -> Result<Vec<File>, Error> {
    Ok(sqlx::query_as(
        "SELECT w.path, o.id, o.size FROM workspace_files w JOIN binary_objects o
           ON o.tenant_id = w.tenant_id AND o.id = w.object_id AND o.run_id = w.run_id
         WHERE w.tenant_id = $1 AND w.run_id = $2 ORDER BY w.path",
    )
    .bind(tenant)
    .bind(run)
    .fetch_all(db)
    .await?)
}

/// Fence state changes with the same run claim used to checkpoint node output.
pub async fn lock(
    tx: &mut Transaction<'_, Postgres>,
    tenant: Uuid,
    claim: Claim,
) -> Result<bool, Error> {
    Ok(sqlx::query_scalar(
        "SELECT true FROM runs WHERE tenant_id = $1 AND id = $2 AND attempts = $3
           AND status = 'running' AND NOT cancel_requested FOR NO KEY UPDATE",
    )
    .bind(tenant)
    .bind(claim.id)
    .bind(claim.attempt)
    .fetch_optional(&mut **tx)
    .await?
    .unwrap_or(false))
}

pub async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    tenant: Uuid,
    claim: Claim,
    action: Action,
) -> Result<Option<Vec<(usize, File)>>, Error> {
    if !lock(tx, tenant, claim).await? {
        return Ok(None);
    }
    let existing = files(&mut **tx, tenant, claim.id).await?;
    let results = match action {
        Action::Glob(globs) => {
            let mut found = Vec::new();
            for (index, glob) in globs.iter().enumerate() {
                for file in existing.iter().filter(|file| glob.matches(&file.path)) {
                    if found.len() == MAX_FILES {
                        return Err(Error::Invalid("workspace glob output exceeds 256 matches"));
                    }
                    found.push((index, file.clone()));
                }
            }
            found
        }
        Action::Read(paths) => {
            let by_path: HashMap<_, _> = existing
                .iter()
                .map(|file| (file.path.as_str(), file))
                .collect();
            paths
                .into_iter()
                .enumerate()
                .map(|(index, path)| {
                    let file = by_path
                        .get(path.as_str())
                        .ok_or(Error::Invalid("workspace file was not found"))?;
                    Ok((index, (*file).clone()))
                })
                .collect::<Result<_, Error>>()?
        }
        Action::Write(writes) => {
            let written = write(tx, tenant, claim.id, &existing, &writes).await?;
            written.into_iter().enumerate().collect()
        }
    };
    Ok(Some(results))
}

async fn write(
    tx: &mut Transaction<'_, Postgres>,
    tenant: Uuid,
    run: Uuid,
    existing: &[File],
    writes: &[WriteFile],
) -> Result<Vec<File>, Error> {
    let mut paths = HashSet::new();
    if writes
        .iter()
        .any(|entry| !paths.insert(entry.path.as_str()))
    {
        return Err(Error::Invalid("workspace write contains duplicate paths"));
    }
    let ids: Vec<_> = writes.iter().map(|entry| entry.object).collect();
    let sizes: HashMap<Uuid, i64> = sqlx::query_as::<_, (Uuid, i64)>(
        "SELECT id, size FROM binary_objects WHERE tenant_id = $1 AND run_id = $2 AND id = ANY($3)",
    )
    .bind(tenant)
    .bind(run)
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .collect();
    let mut manifest: BTreeMap<_, _> = existing
        .iter()
        .map(|file| (file.path.as_str(), file.size))
        .collect();
    let mut results = Vec::with_capacity(writes.len());
    for entry in writes {
        let size = *sizes.get(&entry.object).ok_or(Error::Invalid(
            "binary object was not found in this execution",
        ))?;
        manifest.insert(entry.path.as_str(), size);
        results.push(File {
            path: entry.path.as_str().into(),
            id: entry.object,
            size,
        });
    }
    check_manifest(&manifest)?;
    upsert(tx, tenant, run, &results).await?;
    Ok(results)
}

pub fn check_manifest(manifest: &BTreeMap<&str, i64>) -> Result<(), Error> {
    if manifest.len() > MAX_FILES {
        return Err(Error::Invalid("workspace allows up to 256 files"));
    }
    if manifest
        .values()
        .any(|size| !(0..=MAX_FILE_BYTES).contains(size))
    {
        return Err(Error::Invalid("workspace files are limited to 8 MiB each"));
    }
    if manifest.values().sum::<i64>() > MAX_WORKSPACE_BYTES {
        return Err(Error::Invalid("workspace files exceed 64 MiB total"));
    }
    if manifest.keys().any(|path| {
        path.match_indices('/')
            .any(|(index, _)| manifest.contains_key(&path[..index]))
    }) {
        return Err(Error::Invalid(
            "a workspace path cannot be both a file and a directory",
        ));
    }
    Ok(())
}

/// Replace the workspace inside the caller's fenced run transaction.
pub async fn replace(
    tx: &mut Transaction<'_, Postgres>,
    tenant: Uuid,
    run: Uuid,
    files: &[File],
) -> Result<(), Error> {
    let mut manifest = BTreeMap::new();
    for file in files {
        Path::parse(&file.path).map_err(Error::Invalid)?;
        if manifest.insert(file.path.as_str(), file.size).is_some() {
            return Err(Error::Invalid("workspace contains duplicate paths"));
        }
    }
    check_manifest(&manifest)?;
    sqlx::query("DELETE FROM workspace_files WHERE tenant_id = $1 AND run_id = $2")
        .bind(tenant)
        .bind(run)
        .execute(&mut **tx)
        .await?;
    upsert(tx, tenant, run, files).await
}

async fn upsert(
    tx: &mut Transaction<'_, Postgres>,
    tenant: Uuid,
    run: Uuid,
    files: &[File],
) -> Result<(), Error> {
    let paths: Vec<_> = files.iter().map(|file| file.path.as_str()).collect();
    let objects: Vec<_> = files.iter().map(|file| file.id).collect();
    let written = sqlx::query(
        "INSERT INTO workspace_files (tenant_id, run_id, path, object_id)
         SELECT o.tenant_id, o.run_id, f.path, o.id
         FROM unnest($3::text[], $4::uuid[]) f(path, object)
         JOIN binary_objects o ON o.tenant_id = $1 AND o.run_id = $2 AND o.id = f.object
         ON CONFLICT (tenant_id, run_id, path) DO UPDATE SET object_id = EXCLUDED.object_id",
    )
    .bind(tenant)
    .bind(run)
    .bind(&paths)
    .bind(&objects)
    .execute(&mut **tx)
    .await?;
    if written.rows_affected() != files.len() as u64 {
        return Err(Error::Invalid(
            "binary object was not found in this execution",
        ));
    }
    Ok(())
}
