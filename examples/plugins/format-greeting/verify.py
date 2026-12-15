"""Exercise an isolated local server, worker and fixed production UI. See README."""

import base64
import hashlib
import json
import os
import subprocess
import sys
import time
import tomllib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import grpc
from playwright.sync_api import expect, sync_playwright
from wormation.v1 import auth_pb2 as auth
from wormation.v1 import flow_pb2 as flow
from wormation.v1 import plugin_pb2 as plugin
from wormation.v1 import run_pb2 as run
from wormation.v1 import team_pb2 as team
from wormation.v1.auth_pb2_grpc import AuthServiceStub
from wormation.v1.flow_pb2_grpc import FlowServiceStub
from wormation.v1.plugin_pb2_grpc import PluginServiceStub
from wormation.v1.run_pb2_grpc import RunServiceStub
from wormation.v1.team_pb2_grpc import TeamServiceStub

here = Path(__file__).parent
ui = "http://127.0.0.1:14165"
port = int(os.environ.get("PLUGIN_TEST_PORT", "18165"))
channel = grpc.insecure_channel(f"127.0.0.1:{port}")
email = "admin@example.com"
password = os.environ["WORMATION_BOOTSTRAP_ADMIN_PASSWORD"]


def sign_in():
    return AuthServiceStub(channel).Login(auth.LoginRequest(email=email, password=password))


login = sign_in()
headers = [("authorization", "Bearer " + login.token)]
client = TeamServiceStub(channel)
if login.tenant_selection_required:
    tenants = client.ListTenants(team.ListTenantsRequest(), metadata=headers).tenants
    default = next(t for t in tenants if t.slug == "default")
    client.SwitchTenant(team.SwitchTenantRequest(tenant_id=default.id), metadata=headers)
plugins = PluginServiceStub(channel)
flows = FlowServiceStub(channel)
runs = RunServiceStub(channel)


def catalog():
    return {
        t.type for t in flows.ListNodeTypes(flow.ListNodeTypesRequest(), metadata=headers).types
    }


def upload(path, manifest):
    data = path.read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    print("upload", path, digest)
    request = plugin.UploadPluginRequest(manifest_json=json.dumps(manifest), component=data)
    installed = plugins.ListPlugins(plugin.ListPluginsRequest(), metadata=headers).plugins
    version = next(
        (v for v in installed if v.package == manifest["id"] and v.version == manifest["version"]),
        None,
    )
    if version is None:
        version = plugins.UploadPlugin(request, metadata=headers, timeout=300).plugin
        assert not version.enabled and version.kinds[0] not in catalog()
    assert version.digest == digest
    for enabled in () if version.enabled else (True, False, True):
        request = plugin.SetPluginActivationRequest(
            package=version.package, version=version.version, enabled=enabled
        )
        plugins.SetPluginActivation(request, metadata=headers)
        assert (version.kinds[0] in catalog()) == enabled
    return version.kinds[0]


def save(kind, config):
    draft = flow.Flow(
        name=f"Check {kind[:45]}",
        nodes=[
            flow.FlowNode(id="start", type="trigger.start", config_json="{}"),
            flow.FlowNode(id="test", type=kind, x=300, config_json=json.dumps(config)),
        ],
        edges=[flow.FlowEdge(**{"from": "start", "to": "test"})],
    )
    saved = flows.SaveFlow(flow.SaveFlowRequest(flow=draft), metadata=headers).flow
    return saved.id


def reopen(fid):
    saved = flows.GetFlow(flow.GetFlowRequest(id=fid), metadata=headers).flow
    return next(node for node in saved.nodes if node.id == "test")


def execute(fid, expected=None, error=None, *, preserve_input=True):
    request = run.StartRunRequest(flow_id=fid, input_json='{"name":"Ada"}')
    rid = runs.StartRun(request, metadata=headers).run_id
    deadline = time.monotonic() + 600
    while time.monotonic() < deadline:
        state = runs.GetRun(run.GetRunRequest(run_id=rid), metadata=headers).state
        if state.run.status in ("succeeded", "failed"):
            break
        time.sleep(0.25)
    if error and state.run.status == "failed" and error in state.run.error:
        print(rid, state.run.status, state.run.error[:180])
        return
    data = runs.GetNodeData(
        run.GetNodeDataRequest(run_id=rid, node_id="test", side=run.DATA_SIDE_OUTPUT),
        metadata=headers,
    )
    print(rid, state.run.status, data.items_json, data.error[:180])
    if error:
        assert state.run.status == "failed" and error in data.error, state
    else:
        assert state.run.status == "succeeded", state
        item = {"name": "Ada", **expected} if preserve_input else expected
        assert json.loads(data.items_json) == [item], data


def assets():
    hashes = {
        str(p): hashlib.sha256(p.read_bytes()).hexdigest()
        for p in sorted(Path("admin-ui/dist").rglob("*"))
        if p.is_file()
    }
    assert "admin-ui/dist/index.html" in hashes
    print("UI SHA256", hashlib.sha256(json.dumps(hashes).encode()).hexdigest())
    return hashes


def probe(page):
    before = assets()
    page.goto(ui)
    page.get_by_label("Email", exact=True).fill(email)
    page.get_by_label("Password", exact=True).fill(password)
    page.get_by_role("button", name="Sign in", exact=True).click()
    create = page.get_by_role("button", name="New flow", exact=True)
    tenant = page.get_by_role("main").get_by_role("button").filter(has_text="Default").first
    create.or_(tenant).first.wait_for()
    if tenant.is_visible() and "/select-tenant" in page.url:
        tenant.click()
    create.click()

    def palette():
        page.get_by_role("button", name="Add a node after Start", exact=True).click()
        page.get_by_role("combobox", name="Search nodes").fill("Format greeting")
        return page.get_by_role("option").filter(has_text="Format greeting")

    def inspect(fid):
        page.goto(f"{ui}/flows/{fid}")
        page.locator(".rm-node").filter(has_text="Format greeting").locator(".node-tile").dblclick()
        expect(page.get_by_text("Greeting mode", exact=True)).to_be_visible()

    def persist():
        page.get_by_role("button", name="Save draft*", exact=True).click()
        expect(page.get_by_role("button", name="Save draft", exact=True)).to_be_visible()

    options = palette()
    print("initial palette", options.all_text_contents())
    manifest = tomllib.loads((here / "manifest.toml").read_text())
    kind = upload(here / "target/default.wasm", manifest)
    print("without reload", options.all_text_contents())
    page.reload()
    expect(palette().first).to_be_visible()
    fid = save(kind, {})
    inspect(fid)
    prefix = page.get_by_label("Custom prefix", exact=True)
    expect(prefix).to_be_hidden()
    page.get_by_text("Standard", exact=True).click()
    page.get_by_role("option", name="Custom", exact=True).click()
    prefix.fill("Welcome")
    page.get_by_role("switch", name="Uppercase").click()
    persist()
    inspect(fid)
    expect(prefix).to_have_value("Welcome")
    print(reopen(fid).config_json)
    execute(fid, {"message": "WELCOME ADA"})
    prefix.fill(" ")
    persist()
    execute(fid, error="Custom prefix is required")
    prefix.fill("Welcome")
    page.get_by_text("Custom", exact=True).click()
    page.get_by_role("option", name="Standard", exact=True).click()
    page.get_by_role("switch", name="Uppercase").click()
    expect(prefix).to_be_hidden()
    persist()
    print(reopen(fid).config_json)
    execute(save(kind, {"mode": "custom"}), error="Custom prefix is required")
    v2 = upload(here / "target/compound.wasm", dict(manifest, version="2.0.0"))
    second = save(v2, {})
    inspect(second)
    page.get_by_role("button", name="Add", exact=True).click()
    page.get_by_placeholder("Name", exact=True).fill("language")
    page.get_by_placeholder("Value", exact=True).fill("en")
    persist()
    execute(second, {"message": "Hello Ada", "extras": [{"name": "language", "value": "en"}]})
    unknown = upload(here / "target/unknown.wasm", dict(manifest, version="3.0.0"))
    inspect(save(unknown, {}))
    expect(page.get_by_text("Guest color", exact=True)).to_be_visible()
    expect(page.get_by_label("Guest color")).to_have_count(0)
    assert reopen(fid).type == kind
    inspect(fid)
    expect(page.get_by_text("Extra values")).to_be_hidden()
    execute(fid, {"message": "Hello Ada"})
    assert before == assets()


def starters(directory):
    for name in ("plugin-hello-rust", "plugin-hello-javascript", "plugin-hello-python"):
        root = Path(directory) / name
        bundle = root / "test.wormation-plugin"
        if not bundle.exists():
            subprocess.run(
                [
                    os.getenv("WORMATION_SERVER", "target/debug/wormation-server"),
                    "plugin",
                    "pack",
                    "--manifest",
                    root / "manifest.toml",
                    "--component",
                    root / "plugin.wasm",
                    "--output",
                    bundle,
                ],
                check=True,
            )
        package = json.loads(bundle.read_text())
        assert base64.b64decode(package["component"]) == (root / "plugin.wasm").read_bytes()
        kind = upload(root / "plugin.wasm", package["manifest"])
        fid = save(kind, {"mode": "custom", "greeting": "Hi"})
        assert reopen(fid).type == kind
        execute(fid, {"message": "Hi Ada", "credentialConfigured": False})


def instance_state():
    kind = upload(
        Path("target/state.wasm"), {"id": "state", "version": "1.0.0", "kinds": ["example.hello"]}
    )
    fid = save(kind, {"exercise": "state"})
    with ThreadPoolExecutor(max_workers=3) as pool:
        list(pool.map(lambda _: execute(fid, {"call": 1}, preserve_input=False), range(6)))


def isolation():
    assert "example.hello" in catalog()
    before = catalog()
    for variant, reason in [("default", "manifest kinds"), ("malformed", "invalid plugin form")]:
        request = plugin.UploadPluginRequest(
            manifest_json=json.dumps(
                {"id": "invalid", "version": "1.0.0", "kinds": ["wrong.kind"]}
            ),
            component=(here / f"target/{variant}.wasm").read_bytes(),
        )
        try:
            plugins.UploadPlugin(request, metadata=headers)
            raise AssertionError("Invalid upload unexpectedly accepted")
        except grpc.RpcError as error:
            assert error.code() == grpc.StatusCode.INVALID_ARGUMENT and reason in error.details(), (
                error
            )
        assert catalog() == before
    hello = Path("target/plugins/hello.wasm")
    qualified = upload(
        hello, tomllib.loads(Path("examples/plugins/hello/manifest.toml").read_text())
    )
    execute(save(qualified, {}), {"greeting": "Hello"})
    assert "example.hello" in catalog() and qualified in catalog()
    fault = upload(
        Path("target/contract.wasm"),
        {"id": "contract", "version": "1.0.0", "kinds": ["example.hello"]},
    )
    for exercise, reason in [
        ("http", "not allowed"),
        ("trap", "plugin failed"),
        ("memory", "plugin failed"),
        ("fuel", "plugin failed"),
    ]:
        execute(save(fault, {"exercise": exercise, "url": "https://example.invalid"}), error=reason)
        execute(save(fault, {}), {"greeting": "Hello"})
    fid = save("example.hello", {"greeting": "directory", "port": "custom"})
    with ThreadPoolExecutor(max_workers=3) as pool:
        list(pool.map(lambda _: execute(fid, {"greeting": "directory"}), range(6)))
    memberships = client.ListTenants(team.ListTenantsRequest(), metadata=headers).tenants
    tenant = next((t.id for t in memberships if t.slug == "isolated"), None)
    if not tenant:
        tenant = client.CreateTenant(
            team.CreateTenantRequest(slug="isolated", name="Isolated"), metadata=headers
        ).tenant_id
    # Memberships added after login require a fresh session.
    headers[:] = [("authorization", "Bearer " + sign_in().token)]
    client.SwitchTenant(team.SwitchTenantRequest(tenant_id=tenant), metadata=headers)
    kinds = catalog()
    assert "example.hello" in kinds and not any(k.startswith("tenantpkg.") for k in kinds)
    assert not plugins.ListPlugins(plugin.ListPluginsRequest(), metadata=headers).plugins


if __name__ == "__main__":
    if sys.argv[1] == "browser":
        with sync_playwright() as pw:
            browser = pw.chromium.launch()
            page = browser.new_page(viewport={"width": 1500, "height": 960})
            page.set_default_timeout(10000)
            try:
                probe(page)
            except Exception:
                print(page.locator("body").inner_text()[-900:])
                raise
            finally:
                browser.close()
    elif sys.argv[1] == "starters":
        starters(sys.argv[2])
    elif sys.argv[1] == "isolation":
        isolation()
    elif sys.argv[1] == "state":
        instance_state()
    elif sys.argv[1] == "missing":
        execute(save("example.hello", {}), error="example.hello")
    elif sys.argv[1] == "restored":
        execute(save("example.hello", {}), {"greeting": "Hello"})
    else:
        raise SystemExit("Expected browser, starters, isolation, state, missing or restored")
