# Queue backend comparisons — 2026-12-14

Same Apple M4 Pro, OrbStack and two-CPU PostgreSQL 18 as the
[pre-change baseline](baseline.md). The reference images were built from
`35312d9`; the candidates and shared driver were built in the plan 164 working
tree. JSON `git_sha` describes the driver checkout, not the image. All timed
tests used 100 clients, 30 seconds, three servers and four slots per worker.
Broker tests used `auto` events, a 20 ms relay interval and Kafka partitioning
by run (admission keys take precedence). These are local results, not sizing
guarantees.

## PostgreSQL default

To compare like with like on a variable development host, run the two images
alternately (AB, BA, AB), with a fresh project per run. Compare the median
of each set with `just bench-compare`. `reference-*` and `postgres-*` files
ending in `-0`, `-1`, `-2` are the three repetitions.

| Metric | Previous build | Candidate | Median change |
|---|---|---|---:|
| Ordered small-flow p99 ms (1 client, 1 server, 2 workers, 1,000 runs) | 30.33, 50.24, 100.72 | 50.70, 38.94, 36.34 | −22.5% |
| Throughput runs/s (5 workers) | 119.10, 92.77, 96.13 | 81.83, 99.17, 115.60 | +3.2% |

Both medians meet the 5% non-regression gate. Individual samples vary
substantially. An earlier unpaired control during builds measured 650.77 ms
and 13.03 runs/s on the candidate versus 35.53 ms and 65.47 runs/s on the
reference. The latency series above was isolated from builds and other tests.

## Saturation and connection budget

| Queue | DB limit | 5 workers runs/s | 10 workers runs/s | 20 workers runs/s | 20-worker p99 ms |
|---|---:|---:|---:|---:|---:|
| PostgreSQL (original baseline) | 100 | 37.97 | 99.53 | 0 | timeout |
| Valkey 8 | 100 | 426.37 | 409.50 | 386.83 | 622.48 |
| Kafka 4.1.1 | 100 | 346.90 | 384.40 | 380.27 | 690.95 |
| PostgreSQL | 200 | — | — | 78.13 | 4054.51 |
| Valkey 8 | 200 | — | — | 384.97 | 684.85 |
| Kafka 4.1.1 | 200 | — | — | 373.97 | 634.01 |

The 100-connection PostgreSQL baseline has no finite speedup ratio. The
candidate PostgreSQL run also timed out at that limit. With 200 connections
for **all three** backends, 20-worker throughput was **4.93×** for Valkey
and **4.79×** for Kafka versus PostgreSQL. All three completed without errors
at 200; both external queues also had zero errors at 100. The gain includes
pool sizing: mean connections at 200 were 141.94, 84.78 and 83.28 respectively.
More workers did not improve Valkey throughput beyond five on this machine.

At 200 connections PostgreSQL, Valkey and Kafka respectively generated
13,145, 13,505 and 13,947 WAL bytes per attempted run. Stored output
columns totaled 1,097 bytes per run, largest 290 bytes. These small columns
and the throughput gain with unchanged payload storage do not demonstrate
that payload WAL/TOAST is the primary constraint. WAL is database-wide,
not per table. The conditional Redis payload phase was not activated.

## Additional controls

The broker qualification series used the earlier plan 164 images before
separating the two relay loops, with the same topology and no client errors.

| Check | Valkey | Kafka |
|---|---:|---:|
| Sync webhook p50 / p99 ms across three replicas | 235 / 2162 | 760 / 1021 |
| Noisy tenant completions / range per quiet tenant | 3559 / 169–180 | 6226 / 59–66 |
| Keyed runs/s, 16 keys | 222.57 | 48.77 |
| 10 × 100k worker RSS bytes, pass 1 → pass 9 | 390676480 → 392024064 | 392126464 → 394797056 |
| First page p99 ms, 100 requests | 56.40 | 63.82 |

The last two checks use one server and two workers. RSS grew less than 1%
between passes. Both first-page latencies were below 200 ms. Kafka's
keyed workload was slower than the original 65.73 runs/s PostgreSQL result;
measure representative key distributions before switching.

## Reproduce

```sh
just bench latency-small
BENCH_SERVER_REPLICAS=3 BENCH_WORKER_REPLICAS=5 just bench throughput --clients 100 --seconds 30
BENCH_QUEUE_BACKEND=redis just bench queue-scale
BENCH_QUEUE_BACKEND=kafka just bench queue-scale
BENCH_PG_MAX_CONNECTIONS=200 BENCH_SERVER_REPLICAS=3 BENCH_WORKER_REPLICAS=20 \
  BENCH_QUEUE_BACKEND=kafka just bench throughput --clients 100 --seconds 30
just bench-compare bench/results/queue-backends/postgres-20-200.json bench/results/queue-backends/kafka-20-200.json
```

Repeat the 200-connection command with `postgres` and `redis`. For additional
controls use the [baseline commands](baseline.md) with `BENCH_QUEUE_BACKEND`
set. `BENCH_REUSE_IMAGES=1 BENCH_IMAGE_TAG=...` selects prebuilt images.
See the [recovery drills](../../../docs/modules/setup/pages/queue-backends.adoc)
for worker kills, readiness, broker outages and cutover checks.
