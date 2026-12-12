# Tenant search baseline — 2026-12-12

Run `just bench tenant-search --require-success` to reproduce the benchmark.
It measures the complete `SearchTenant` RPC (including session authentication)
with eight concurrent clients and 128 requests per query type after a warm-up.
The search tenant has 12,000 named resources across six kinds and 1 million
retained runs; two neighboring tenants each have 1,800 resources and 10,000
runs. The browser debounce is outside the measurement.

The [baseline](wormation-tenant-search.json) ran a release build on an Apple M4
Pro with OrbStack, a two-CPU server, and a two-CPU PostgreSQL 18 instance. All
512 requests succeeded, and all four query types met the 150 ms warm p95
target with the existing schema.

| Query | p50 | p95 | p99 |
|---|---:|---:|---:|
| Common prefix (`invoice`) | 91.4 ms | 101.7 ms | 105.3 ms |
| Broad substring (`voice`) | 92.8 ms | 102.5 ms | 104.4 ms |
| No match | 27.2 ms | 91.8 ms | 95.0 ms |
| Full run ID | 55.6 ms | 92.2 ms | 128.3 ms |

A separate PostgreSQL `auto_explain` run with analysis and buffers enabled
confirmed that the flow-name query scanned only the active tenant's 2,000-row
flow partition. It used a top-N sort to shortlist six rows (the five displayed
results plus the overflow check) before looking up folder context. The exact
run query used `runs_tenant_id_id_key` and returned one row with one index
search on `(tenant_id, id)`. These plans did not require a new search index.
