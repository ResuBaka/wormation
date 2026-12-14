use std::{collections::BTreeMap, time::Instant};

use anyhow::{Context, Result, ensure};
use sqlx::{PgPool, postgres::PgPoolOptions};
use tokio::task::JoinSet;
use uuid::Uuid;
use wormation_api_proto::{
    CreateTenantRequest, SearchTenantRequest, SwitchTenantRequest,
    search_service_client::SearchServiceClient, team_service_client::TeamServiceClient,
};
use wormation_bench::record_percentiles;

use crate::{
    Run,
    wormation::{login, with_auth},
    write_result,
};

const RESOURCES: i64 = 2_000; // Per category, including installed packages and their drafts.
const RUNS: i64 = 1_000_000;

async fn seed(pool: &PgPool, tenant: Uuid, resources: i64, runs: i64) -> Result<Uuid> {
    let mut tx = pool.begin().await?;
    for sql in [
        "INSERT INTO flows (tenant_id, name, definition)
         SELECT $1, 'Invoice flow ' || i, '{}'
         FROM generate_series(1, $2) i",
        "INSERT INTO flow_folders (tenant_id, name)
         SELECT $1, 'Invoice folder ' || i FROM generate_series(1, $2) i",
        "INSERT INTO internal_tables (tenant_id, name)
         SELECT $1, 'Invoice table ' || i FROM generate_series(1, $2) i",
        "INSERT INTO credentials (id, tenant_id, name, type, sealed_fields, key_id, public_meta)
         SELECT gen_random_uuid(), $1, 'Invoice credential ' || i, 'httpBearer', '{}', 'bench', '{}'
         FROM generate_series(1, $2) i",
        "INSERT INTO flow_packages (tenant_id, name, draft)
         SELECT $1, 'bench/invoice-' || i, jsonb_build_object('title', 'Invoice draft ' || i)
         FROM generate_series(1, $2) i",
        "INSERT INTO flow_package_releases
           (tenant_id, name, version, digest, major, minor, patch, summary, artifact, environment, variables)
         SELECT $1, 'bench/invoice-' || i, 'v1', 'bench-' || i, 1, 0, 0,
                jsonb_build_object('title', 'Invoice package ' || i), '{}', 'default', '{}'
         FROM generate_series(1, $2) i",
    ] {
        sqlx::query(sql)
            .bind(tenant)
            .bind(resources)
            .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "INSERT INTO flow_versions (tenant_id, flow_id, version, name, definition, settings)
         SELECT tenant_id, id, 1, name, definition, settings FROM flows WHERE tenant_id = $1",
    )
    .bind(tenant)
    .execute(&mut *tx)
    .await?;
    let flow: Uuid = sqlx::query_scalar("SELECT id FROM flows WHERE tenant_id = $1 LIMIT 1")
        .bind(tenant)
        .fetch_one(&mut *tx)
        .await?;
    let id: Uuid = sqlx::query_scalar(
        "WITH inserted AS (
            INSERT INTO runs (tenant_id, flow_id, trigger, definition, mode, status, finished_at)
            SELECT $1, $2, 'manual', '{}', 'manual', 'succeeded', now()
            FROM generate_series(1, $3) RETURNING id
         ) SELECT id FROM inserted LIMIT 1",
    )
    .bind(tenant)
    .bind(flow)
    .bind(runs)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(id)
}

pub async fn run(args: &Run) -> Result<()> {
    ensure!(
        args.tenant.is_none()
            && args.seconds.is_none()
            && args.capture.is_none()
            && args.rows_per_bucket.is_none()
            && !args.parallel_nodes
            && args.data_policy == super::StoragePolicy::Full,
        "tenant-search provisions its own fixture; use --clients and --runs to set the load"
    );
    let clients = args.clients.unwrap_or(8) as usize;
    let requests = args.runs.map_or(args.scenario.runs(), |n| n as usize);
    let pool = PgPoolOptions::new().connect(&args.database_url).await?;
    let (channel, auth, _) = login(args).await?;
    let mut team = TeamServiceClient::new(channel.clone());
    let create = || CreateTenantRequest {
        name: "Tenant search benchmark".into(),
        slug: format!("search-bench-{}", Uuid::new_v4().simple()),
        ..Default::default()
    };
    let tenant = team
        .create_tenant(with_auth(&auth, create()))
        .await?
        .into_inner()
        .tenant_id;
    let run_id = seed(&pool, tenant.parse()?, RESOURCES, RUNS).await?;
    for _ in 0..2 {
        let other = team
            .create_tenant(with_auth(&auth, create()))
            .await?
            .into_inner()
            .tenant_id;
        seed(&pool, other.parse()?, 300, 10_000).await?;
    }
    sqlx::query("ANALYZE").execute(&pool).await?;
    team.switch_tenant(with_auth(
        &auth,
        SwitchTenantRequest {
            tenant_id: tenant.clone(),
        },
    ))
    .await?;

    let mut metrics = BTreeMap::new();
    let mut errors = Vec::new();
    for (name, query, expected_groups) in [
        ("prefix", "invoice".into(), 6),
        ("substring", "voice".into(), 6),
        ("no_match", "definitely not indexed".into(), 0),
        ("run_id", run_id.to_string(), 1),
    ] {
        let input = SearchTenantRequest {
            query,
            expected_tenant_id: tenant.clone(),
            ..Default::default()
        };
        let client = SearchServiceClient::new(channel.clone());
        let probe = client
            .clone()
            .search_tenant(with_auth(&auth, input.clone()))
            .await
            .with_context(|| format!("warming up {name}"))?;
        ensure!(
            probe.into_inner().groups.len() == expected_groups,
            "unexpected {name} result"
        );
        let mut jobs = JoinSet::new();
        for slot in 0..clients.min(requests) {
            let mut client = client.clone();
            let request = with_auth(&auth, input.clone());
            let (metadata, _, message) = request.into_parts();
            jobs.spawn(async move {
                let mut observations = Vec::new();
                for _ in (slot..requests).step_by(clients) {
                    let mut request = tonic::Request::new(message.clone());
                    *request.metadata_mut() = metadata.clone();
                    let start = Instant::now();
                    let response = client.search_tenant(request).await;
                    observations.push((start.elapsed().as_secs_f64() * 1_000.0, response));
                }
                observations
            });
        }
        let mut samples = Vec::new();
        while let Some(job) = jobs.join_next().await {
            for (ms, response) in job? {
                match response {
                    Ok(result) if result.get_ref().groups.len() == expected_groups => {
                        samples.push(ms)
                    }
                    Ok(_) => errors.push(format!("unexpected {name} result")),
                    Err(error) => errors.push(error.to_string()),
                }
            }
        }
        record_percentiles(&mut metrics, name, &mut samples);
    }
    metrics.insert("named_resources".into(), (6 * RESOURCES) as f64);
    metrics.insert("retained_runs".into(), RUNS as f64);
    write_result(args, clients, None, requests * 4, errors, metrics)
}
