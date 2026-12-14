"""Verify the tag before building and the exact embedded input after building."""
import hashlib
import re
import subprocess
import sys
import tomllib
from pathlib import Path

version = tomllib.loads(Path("Cargo.toml").read_text())["workspace"]["package"]["version"]
text = Path("CHANGELOG.md").read_bytes()
if not re.search(rf"^## (?:\[v?{re.escape(version)}\]|v?{re.escape(version)})(?: - \d{{4}}-\d\d-\d\d)?(?: \[YANKED\])?$", text.decode(), re.M):
    sys.exit(f"Missing release heading for {version}")
mode, value = sys.argv[1:]
if mode == "--tag":
    if value != f"v{version}":
        sys.exit(f"Tag {value} differs from workspace v{version}")
elif mode == "--image":
    result = subprocess.check_output(["docker", "run", "--rm", value, "--verify-changelog"], text=True).strip()
    if result != f"{version} {hashlib.sha256(text).hexdigest()}":
        sys.exit(f"Image version or changelog mismatch: {result}")
else:
    sys.exit("Expected --tag or --image")
print(f"Verified Wormation {version}: {value}")
