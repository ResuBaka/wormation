"""Verify WIT, SDK, manifest and fixture parity across the three Hello World plugin templates."""

import json
import sys
import tomllib
from pathlib import Path

parent = Path(sys.argv[1]) if len(sys.argv) > 1 else Path("..")
host_wit = Path("crates/plugin-sdk/wit/node.wit").read_text()

repos = [
    ("plugin-hello-rust", "hello-rust", "example.hello-rust"),
    ("plugin-hello-javascript", "hello-javascript", "example.hello-javascript"),
    ("plugin-hello-python", "hello-python", "example.hello-python"),
]

shared_files = ("items.json", "config.json", "expected.json", "check.py", ".gitignore", "LICENSE")
reference = {}

for repo_name, pkg_id, kind in repos:
    root = parent / repo_name
    assert root.is_dir(), f"Missing sibling repository: {root}"

    manifest = tomllib.loads((root / "manifest.toml").read_text())
    assert manifest["id"] == pkg_id, (repo_name, manifest)
    assert manifest["kinds"] == [kind], (repo_name, manifest)
    assert manifest["hosts"] == ["postman-echo.com"], (repo_name, manifest)
    assert manifest["http_credential"] is True, (repo_name, manifest)

    if repo_name == "plugin-hello-rust":
        cargo = tomllib.loads((root / "Cargo.toml").read_text())
        assert cargo["package"]["name"] == pkg_id
        assert cargo["package"]["version"] == manifest["version"]
        assert (root / "Cargo.lock").is_file(), "plugin-hello-rust must commit Cargo.lock"
    else:
        assert (root / "wit/node.wit").read_text() == host_wit, f"WIT drift in {repo_name}"

    for rel in shared_files:
        text = (root / rel).read_text()
        if rel not in reference:
            reference[rel] = text
        else:
            assert text == reference[rel], f"Shared file {rel} differs in {repo_name}"

    # Ensure JSON fixtures parse cleanly.
    json.loads((root / "items.json").read_text())
    json.loads((root / "config.json").read_text())
    json.loads((root / "expected.json").read_text())

print("All three Hello World plugin template repositories match WIT, manifest and fixture parity.")
