use sha2::{Digest, Sha256};

use super::*;
use wormation_triggers::strava::Delivery;

pub async fn link(pool: &PgPool, tenant: Uuid, application: i64, athlete: i64) -> Result<()> {
    sqlx::query(
        "INSERT INTO strava_athletes (tenant_id, application_id, athlete_id) VALUES ($1, $2, $3)
         ON CONFLICT (tenant_id, application_id, athlete_id) DO UPDATE
         SET linked_at = EXCLUDED.linked_at",
    )
    .bind(tenant)
    .bind(application)
    .bind(athlete)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn unlink(
    pool: &PgPool,
    tenant: Uuid,
    application: i64,
    athlete: i64,
    event_time: Option<i64>,
) -> Result<bool> {
    let removed = sqlx::query(
        "DELETE FROM strava_athletes
          WHERE tenant_id = $1 AND application_id = $2 AND athlete_id = $3
            AND ($4::bigint IS NULL OR floor(extract(epoch FROM linked_at)) <= $4)",
    )
    .bind(tenant)
    .bind(application)
    .bind(athlete)
    .bind(event_time)
    .execute(pool)
    .await?;
    Ok(removed.rows_affected() != 0)
}

pub async fn deliver(
    pool: &PgPool,
    tenant: Uuid,
    application: i64,
    event: &Delivery,
) -> Result<()> {
    if event.is_deauthorization() {
        unlink(
            pool,
            tenant,
            application,
            event.owner_id,
            Some(event.event_time),
        )
        .await?;
        return Ok(());
    }
    if !event.is_activity() {
        return Ok(());
    }
    let mut tx = pool.begin().await?;
    let linked: Option<i64> = sqlx::query_scalar(
        "SELECT athlete_id FROM strava_athletes
          WHERE tenant_id = $1 AND application_id = $2 AND athlete_id = $3 FOR SHARE",
    )
    .bind(tenant)
    .bind(application)
    .bind(event.owner_id)
    .fetch_optional(&mut *tx)
    .await?;
    if linked.is_none() {
        return Ok(());
    }
    let route = strava::route_key(application, event.owner_id);
    let routes: Vec<(Uuid, String, Uuid)> = sqlx::query_as(
        "SELECT flow_id, node_id, generation FROM trigger_registrations
          WHERE tenant_id = $1 AND kind = 'strava_activity' AND key = $2 ORDER BY flow_id, node_id",
    )
    .bind(tenant)
    .bind(route)
    .fetch_all(&mut *tx)
    .await?;
    let payload = json!({"verified":false, "applicationId":application, "event":event});
    let key = Sha256::digest(serde_json::to_vec(event)?).into();
    for (flow, node, generation) in routes {
        // Publish and deactivate lock the flow before touching registrations.
        let active: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM flows WHERE tenant_id = $1 AND id = $2 AND enabled FOR SHARE",
        )
        .bind(tenant)
        .bind(flow)
        .fetch_optional(&mut *tx)
        .await?;
        if active.is_none() {
            continue;
        }
        let config: Option<Json<Kind>> = sqlx::query_scalar(
            "SELECT config FROM trigger_registrations
              WHERE tenant_id = $1 AND flow_id = $2 AND node_id = $3 AND generation = $4
                AND kind = 'strava_activity' FOR UPDATE",
        )
        .bind(tenant)
        .bind(flow)
        .bind(&node)
        .bind(generation)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(Json(Kind::StravaActivity(config))) = config else {
            continue;
        };
        let outcome = if !config.aspects.contains(&event.aspect_type) {
            "ignored"
        } else if claim_delivery(&mut tx, tenant, flow, generation, &key, 86_400).await? {
            let start = queue::Start {
                node: Some(&node),
                ..queue::Start::new(strava::REGISTRATION, queue::RunMode::Trigger)
            };
            let run = queue::enqueue(&mut *tx, tenant, flow, start, &payload, None).await?;
            if run.is_none() {
                continue;
            }
            "enqueued"
        } else {
            "duplicate"
        };
        sqlx::query(
            "UPDATE trigger_registrations
              SET delivery_received_at = statement_timestamp(), delivery_outcome = $4
              WHERE tenant_id = $1 AND flow_id = $2 AND node_id = $3",
        )
        .bind(tenant)
        .bind(flow)
        .bind(node)
        .bind(outcome)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}
