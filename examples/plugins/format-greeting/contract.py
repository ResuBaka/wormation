"""Run from the Wormation root after building the format and contract fixtures."""

import hashlib
import json
import subprocess
import tempfile
from pathlib import Path

root = Path(__file__).parent / "target"
cli = ["target/debug/wormation-server", "plugin"]
contract = Path("target/contract.wasm")


def check(path, config, expected=None, failure=None):
    settings.write_text(json.dumps(config))
    result = subprocess.run(
        [*cli, "test", path, "--items", items, "--config", settings],
        check=False,
        capture_output=True,
        text=True,
        timeout=90,
    )
    if failure:
        assert result.returncode and failure in result.stderr, result
        print(path.name, config, result.stderr[:180])
        check(contract, {"port": "custom"}, {"custom": [{"greeting": "Hello"}]})
    else:
        assert result.returncode == 0, result.stderr
        assert json.loads(result.stdout) == expected


with tempfile.TemporaryDirectory() as tmp:
    directory = Path(tmp)
    items = directory / "items.json"
    settings = directory / "config.json"
    items.write_text("[{}]")
    corrupt = directory / "bad.wasm"
    corrupt.write_bytes(b"not a component")
    wasi = directory / "wasi.wasm"
    wat = directory / "wasi.wat"
    wat.write_text(
        '(component (import "wasi:cli/environment@0.2.0" (instance (export "get-environment" (func)))))'
    )
    subprocess.run(["wasm-tools", "parse", wat, "-o", wasi], check=True)
    for path, failure in [
        (corrupt, "compile component"),
        (root / "wasm32-unknown-unknown/release/format_greeting.wasm", "compile component"),
        (wasi, "wasi:cli/environment"),
        (root / "duplicate.wasm", "duplicate node kinds"),
        (root / "reserved.wasm", "reserved plugin node kind"),
        (root / "malformed.wasm", "invalid plugin form"),
    ]:
        print(hashlib.sha256(path.read_bytes()).hexdigest())
        check(path, {}, failure=failure)
    for exercise, reason in [
        ("trap", "plugin failed"),
        ("memory", "plugin failed"),
        ("fuel", "plugin failed"),
        ("http", "allowed"),
    ]:
        check(contract, {"exercise": exercise, "url": "https://example.invalid"}, failure=reason)
    for extension in ("wormation-plugin", "rmplugin"):
        bundle = directory / f"hello.{extension}"
        subprocess.run(
            [
                *cli,
                "pack",
                "--manifest",
                "examples/plugins/hello/manifest.toml",
                "--component",
                contract,
                "--output",
                bundle,
            ],
            check=True,
        )
        check(bundle, {}, {"main": [{"greeting": "Hello"}]})
