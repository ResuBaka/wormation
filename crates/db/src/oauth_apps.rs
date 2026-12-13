use chrono::{DateTime, Utc};
use sqlx::{Postgres, Transaction, types::Json};
use wormation_credentials::{Address, ExternalFields, OpenKey, PublicMeta, SealedFields};

use crate::{PgPool, Result, Uuid};

#[derive(sqlx::FromRow)]
pub struct Metadata {
    pub id: Uuid,
    pub provider_id: String,
    pub name: String,
    pub client_id: String,
    pub key_id: String,
    pub has_sealed_fields: bool,
    pub external_fields: Json<ExternalFields>,
    pub managed_fields: Json<crate::secret_managers::Approved>,
    pub public_meta: Json<PublicMeta>,
    pub credential_count: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(sqlx::FromRow)]
pub struct Encrypted {
    #[sqlx(flatten)]
    pub metadata: Metadata,
    pub sealed_fields: Json<SealedFields>,
}

macro_rules! app_columns {
    () => {
        "a.id, a.provider_id, a.name, a.client_id, a.key_id,
         a.sealed_fields <> '{}'::jsonb AS has_sealed_fields,
         a.external_fields,a.managed_fields, a.public_meta,
         (SELECT count(*) FROM credentials c WHERE c.tenant_id = a.tenant_id AND c.oauth_app_id = a.id) AS credential_count,
         a.created_at, a.updated_at"
    };
}

pub async fn list(pool: &PgPool, tenant: Uuid) -> Result<Vec<Metadata>> {
    Ok(sqlx::query_as(concat!(
        "SELECT ",
        app_columns!(),
        " FROM oauth_apps a WHERE a.tenant_id = $1 ORDER BY lower(a.name), a.id"
    ))
    .bind(tenant)
    .fetch_all(pool)
    .await?)
}

pub async fn get(pool: &PgPool, address: Address) -> Result<Option<Metadata>> {
    Ok(sqlx::query_as(concat!(
        "SELECT ",
        app_columns!(),
        " FROM oauth_apps a WHERE a.tenant_id = $1 AND a.id = $2"
    ))
    .bind(address.tenant)
    .bind(address.credential)
    .fetch_optional(pool)
    .await?)
}

pub async fn sealed(pool: &PgPool, address: Address) -> Result<Option<Encrypted>> {
    Ok(sqlx::query_as(concat!(
        "SELECT ",
        app_columns!(),
        ", a.sealed_fields FROM oauth_apps a WHERE a.tenant_id = $1 AND a.id = $2"
    ))
    .bind(address.tenant)
    .bind(address.credential)
    .fetch_optional(pool)
    .await?)
}

pub struct Create<'a> {
    pub address: Address,
    pub owner: Uuid,
    pub provider_id: &'a str,
    pub name: &'a str,
    pub client_id: &'a str,
    pub key_id: &'a str,
    pub sealed_fields: &'a SealedFields,
    pub managed: &'a crate::secret_managers::Bindings,
    pub external_fields: &'a ExternalFields,
    pub public_meta: &'a PublicMeta,
}

pub async fn create(pool: &PgPool, app: Create<'_>) -> Result<Metadata> {
    let mut tx = pool.begin().await?;
    let managed = crate::secret_managers::bind(&mut tx, app.address.tenant, app.managed).await?;
    let row = sqlx::query_as(
        "INSERT INTO oauth_apps
             (tenant_id, id, created_by, provider_id, name, client_id, key_id,
              sealed_fields, external_fields, public_meta,managed_fields)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10,$11)
         RETURNING id, provider_id, name, client_id, key_id,
                   sealed_fields <> '{}'::jsonb AS has_sealed_fields,
                   external_fields,managed_fields, public_meta, 0::bigint AS credential_count,
                   created_at, updated_at",
    )
    .bind(app.address.tenant)
    .bind(app.address.credential)
    .bind(app.owner)
    .bind(app.provider_id)
    .bind(app.name)
    .bind(app.client_id)
    .bind(app.key_id)
    .bind(Json(app.sealed_fields))
    .bind(Json(app.external_fields))
    .bind(Json(app.public_meta))
    .bind(Json(managed))
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(row)
}

pub struct Changes<'a> {
    pub name: &'a str,
    pub key_id: &'a str,
    pub fields: &'a SealedFields,
    pub managed: &'a crate::secret_managers::Bindings,
    pub references: &'a ExternalFields,
}

pub async fn update(
    pool: &PgPool,
    address: Address,
    changes: Changes<'_>,
) -> Result<Option<Metadata>> {
    let mut tx = pool.begin().await?;
    let managed = crate::secret_managers::bind(&mut tx, address.tenant, changes.managed).await?;
    let row=sqlx::query_as(concat!(
        "UPDATE oauth_apps a
            SET name = coalesce(nullif($3, ''), a.name),
                key_id = CASE WHEN a.sealed_fields = '{}'::jsonb THEN $4 ELSE a.key_id END,
                sealed_fields = (a.sealed_fields - ARRAY(SELECT jsonb_object_keys($6::jsonb || $7::jsonb))) || $5,
                external_fields = (a.external_fields - ARRAY(SELECT jsonb_object_keys($5 || $7::jsonb))) || $6,
              managed_fields = (a.managed_fields - ARRAY(SELECT jsonb_object_keys($5 || $6::jsonb))) || $7,
                updated_at = clock_timestamp()
          WHERE a.tenant_id = $1 AND a.id = $2
            AND (a.key_id = $4 OR $5 = '{}'::jsonb OR a.sealed_fields = '{}'::jsonb)
         RETURNING ",
        app_columns!()
    ))
    .bind(address.tenant)
    .bind(address.credential)
    .bind(changes.name)
    .bind(changes.key_id)
    .bind(Json(changes.fields))
    .bind(Json(changes.references)).bind(Json(managed)).fetch_optional(&mut *tx).await?;
    if row.is_some() {
        tx.commit().await?;
    }
    Ok(row)
}

pub async fn replace_secrets(
    pool: &PgPool,
    address: Address,
    expected: DateTime<Utc>,
    key_id: &str,
    fields: &SealedFields,
) -> Result<Option<Metadata>> {
    Ok(sqlx::query_as(concat!(
        "UPDATE oauth_apps a
            SET key_id = $4, sealed_fields = $5,
                external_fields = a.external_fields - ARRAY(SELECT jsonb_object_keys($5)),
                managed_fields = a.managed_fields - ARRAY(SELECT jsonb_object_keys($5)),
                updated_at = clock_timestamp()
          WHERE a.tenant_id = $1 AND a.id = $2 AND a.updated_at = $3 AND a.key_id <> $4
         RETURNING ",
        app_columns!()
    ))
    .bind(address.tenant)
    .bind(address.credential)
    .bind(expected)
    .bind(key_id)
    .bind(Json(fields))
    .fetch_optional(pool)
    .await?)
}

pub enum Delete {
    Deleted,
    Referenced,
    NotFound,
}

pub async fn delete(pool: &PgPool, address: Address) -> Result<Delete> {
    let mut tx = pool.begin().await?;
    let exists: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM oauth_apps WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
            .bind(address.tenant)
            .bind(address.credential)
            .fetch_optional(&mut *tx)
            .await?;
    if exists.is_none() {
        return Ok(Delete::NotFound);
    }
    let outcome = sqlx::query(
        "DELETE FROM oauth_apps WHERE tenant_id = $1 AND id = $2
            AND NOT EXISTS (
                SELECT 1 FROM credentials WHERE tenant_id = $1 AND oauth_app_id = $2
            )",
    )
    .bind(address.tenant)
    .bind(address.credential)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(if outcome.rows_affected() == 1 {
        Delete::Deleted
    } else {
        Delete::Referenced
    })
}

pub(crate) async fn rotate_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    old: &OpenKey,
    new: &OpenKey,
    managers: bool,
) -> Result<u64> {
    let (select, update) =
        if managers {
            ("SELECT tenant_id, id, sealed_fields FROM secret_managers
            WHERE key_id = $1 AND ($2::uuid IS NULL OR (id, tenant_id) > ($2, $3))
            ORDER BY id, tenant_id LIMIT 100 FOR UPDATE",
        "UPDATE secret_managers SET sealed_fields = $3, key_id = $4, revision = revision + 1,
            checked_at = NULL, result = NULL WHERE tenant_id = $1 AND id = $2")
        } else {
            ("SELECT tenant_id, id, sealed_fields FROM oauth_apps
            WHERE key_id = $1 AND ($2::uuid IS NULL OR (id, tenant_id) > ($2, $3))
            ORDER BY id, tenant_id LIMIT 100 FOR UPDATE",
        "UPDATE oauth_apps SET sealed_fields = $3, key_id = $4, updated_at = clock_timestamp()
            WHERE tenant_id = $1 AND id = $2")
        };
    let old_id = old.public().id();
    let new_key = new.public();
    let new_id = new_key.id();
    let mut count = 0;
    let mut after = None;
    loop {
        let rows: Vec<(Uuid, Uuid, Json<SealedFields>)> = sqlx::query_as(select)
            .bind(&old_id)
            .bind(after.map(|(id, _)| id))
            .bind(after.map(|(_, tenant)| tenant))
            .fetch_all(&mut **tx)
            .await?;
        if rows.is_empty() {
            break;
        }
        for (tenant, id, sealed) in rows {
            let address = Address {
                tenant,
                credential: id,
            };
            let open = old.open_fields(address, &sealed.0)?;
            let updated = new_key.seal_fields(address, &open)?;
            sqlx::query(update)
                .bind(tenant)
                .bind(id)
                .bind(Json(updated))
                .bind(&new_id)
                .execute(&mut **tx)
                .await?;
            count += 1;
            after = Some((id, tenant));
        }
    }
    Ok(count)
}
