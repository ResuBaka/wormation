"""Exercise two API replicas, a real worker kill, and optional long Kafka handoff."""
import argparse
import json
import os
import subprocess
import time
import urllib.error
import urllib.request


def compose(*args):
    return subprocess.check_output(
        ["docker", "compose", "-p", f"wormation-recovery-{os.getpid()}",
         "-f", "bench/compose.yml", "--profile", "bench", "--profile", "fork",
         "--profile", broker, *args], text=True,
    ).strip()


def sql(query):
    return compose("exec", "-T", "postgres", "psql", "-U", "bench", "-Atc", query)


def until(read, expected, seconds):
    deadline = time.monotonic() + seconds
    while True:
        try:
            actual = read()
        except OSError as error:
            actual = str(error)
        if actual == expected:
            return
        if time.monotonic() >= deadline:
            raise RuntimeError(f"expected {expected!r}, got {actual!r}")
        time.sleep(0.25)


def rpc(method, body, token=None):
    headers = ["-H", "Authorization: Bearer " + token] if token else []
    return json.loads(subprocess.check_output(
        ["admin-ui/node_modules/.bin/buf", "curl", "--protocol", "grpcweb",
         "--schema", "proto", *headers, "-d", json.dumps(body),
         f"{servers[0]}/wormation.v1.{method}"], text=True,
    ))


def flow(path, mode, kind, config):
    rpc("FlowService/SaveFlow", {"flow": {
        "enabled": True, "name": path, "nodes": [
            {"id": "start", "type": "trigger.webhook",
             "configJson": json.dumps({"path": path, "responseMode": mode})},
            {"id": "last", "type": kind, "configJson": json.dumps(config)},
        ], "edges": [{"from": "start", "to": "last"}],
    }}, token)


def post(server, path):
    request = urllib.request.Request(f"{server}/webhook/default/{path}",
                                     data=b'{"order":7}', headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(request, timeout=40) as response:
        return response.status, json.load(response)


def blocked_run():
    compose("pause", "delayed-mock")
    status, result = post(servers[0], "recovery")
    assert status == 202
    from uuid import UUID
    run = UUID(result["run_id"])
    until(lambda: sql(f"SELECT status FROM node_runs WHERE run_id='{run}' AND node_id='last'"), "running", 15)
    return run


def status_of(run):
    return sql(f"SELECT status||':'||attempts FROM runs WHERE id='{run}'")


def ready(service):
    try:
        with urllib.request.urlopen(service + "/readyz", timeout=3) as response:
            return response.status
    except urllib.error.HTTPError as error:
        return error.code


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("backend", choices=["postgres", "redis", "kafka"])
    parser.add_argument("--long", action="store_true", help="Hold a running node past 300 seconds")
    args = parser.parse_args()
    broker = "valkey" if args.backend == "redis" else args.backend
    os.environ["BENCH_QUEUE_BACKEND"] = args.backend
    try:
        if broker != "postgres":
            compose("up", "-d", "--wait", broker)
        compose("up", "-d", "--wait", "--no-build", "--scale", "server=2", "--scale", "worker=2")
        servers = ["http://" + compose("port", "--index", str(i), "server", "8080") for i in [1, 2]]
        workers = ["http://" + compose("port", "--index", str(i), "worker", "9091") for i in [1, 2]]
        for endpoint in servers + workers:
            until(lambda: ready(endpoint), 200, 45)
        if broker != "postgres":
            compose("pause", broker)
            try:
                for endpoint in servers + workers:
                    until(lambda: ready(endpoint), 503, 15)
            finally:
                compose("unpause", broker)
            for endpoint in servers + workers:
                until(lambda: ready(endpoint), 200, 45)
            print(args.backend, "server and worker readiness 200 → 503 → 200", flush=True)
        token = rpc("AuthService/Login", {"email": "bench@example.invalid", "password": "local-bench-password"})["token"]
        flow("reply", "respond", "core.respond", {"status": 201, "body": "{{ $json.body }}"})
        flow("finished", "whenFinished", "core.noop", {})
        flow("recovery", "immediately", "core.http",
             {"url": "http://delayed-mock:8080/slow", "method": "GET", "timeoutSecs": 500})
        for server in servers:
            assert post(server, "reply") == (201, {"order": 7})
            status, body = post(server, "finished")
            assert status == 200 and body["body"] == {"order": 7}
        print(args.backend, "both webhook modes passed on both replicas", flush=True)
        if args.long:
            run = blocked_run()
            started = time.monotonic()
            while time.monotonic() - started < 305:
                assert status_of(run) == "running:1"
                assert post(servers[1], "reply") == (201, {"order": 7})
                time.sleep(10)
            compose("unpause", "delayed-mock")
            until(lambda: status_of(run), "succeeded:1", 15)
            print(args.backend, "long-running claim retained and sibling requests served", flush=True)
        run = blocked_run()
        worker = sql(f"SELECT worker_id FROM runs WHERE id='{run}'")
        owner, = [cid for cid in compose("ps", "-q", "worker").splitlines() if cid.startswith(worker)]
        subprocess.run(["docker", "kill", owner], check=True)
        compose("unpause", "delayed-mock")
        until(lambda: status_of(run), "succeeded:2", 90)
        print(args.backend, "worker killed, peer completed attempt 2")
    finally:
        subprocess.run(["docker", "compose", "-p", f"wormation-recovery-{os.getpid()}",
                        "-f", "bench/compose.yml", "--profile", "*", "unpause", "delayed-mock"], check=False)
        compose("down", "-v")
