# PostgreSQL baseline — 2026-12-14

Server and worker images from 35312d9, with the new benchmark driver. Apple M4 Pro,
OrbStack (arm64, 14 CPUs, 16,818,343,936 bytes), PostgreSQL 18 (2 CPUs,
100 connections), full data policy. These are single runs on a shared development
host, not capacity estimates. Timed tests used 100 clients for 30 seconds, three
API replicas and four slots per worker. Only sync-webhook distributes requests
across all replicas. Throughput counts completions in the window; latencies
include draining. The 20-worker run recorded ten errors.

| Scenario | Workers | Runs/s | Client p50 ms | p99 ms | Attempts |
|---|---:|---:|---:|---:|---:|
| throughput | 5 | 37.97 | 2519.30 | 3469.78 | 1239 |
| throughput | 10 | 99.53 | 735.00 | 2815.06 | 3086 |
| throughput | 20 | 0 | — | — | 100 |
| queue-fairness | 5 | 70.20 | 1065.30 | 4145.84 | 2206 |
| keyed-admission | 5 | 65.73 | 761.04 | 5354.61 | 2072 |
| sync-webhook | 5 | 103.67 | 713.42 | 4287.85 | 3210 |

At 20 workers the samples include HTTP 500 and `querying run completion:
pool timed out while waiting for an open connection`. No in-window completion
latency or meaningful speedup ratio is available. The other scenarios reported
no errors. The noisy tenant completed 1491 runs; each quiet tenant completed
143 (p99 696–740 ms). Keyed admission exercised 16 distinct hashes.

With one API replica and two workers, latency-small (1000 runs) measured
15.33/25.86 ms p50/p99, editor-page (100 requests) 56.92/66.44 ms.
Big-data (three 10 × 100k runs) peaked at 406,794,240 bytes on pass 1
and 409,427,968 bytes on pass 9.

```sh
just bench queue-scale
BENCH_SERVER_REPLICAS=3 BENCH_WORKER_REPLICAS=5 just bench queue-fairness --seconds 30
BENCH_SERVER_REPLICAS=3 BENCH_WORKER_REPLICAS=5 just bench keyed-admission --seconds 30
BENCH_WORKER_REPLICAS=5 just bench sync-webhook --seconds 30
just bench latency-small
just bench big-data
just bench editor-page
```
