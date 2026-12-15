# Plugin verification — 2026-12-14

Wormation `0f88e7d2465cd479c8587253d2b82af22446c71d` (0.15.0) plus the
form-admission checks in this change, macOS arm64, debug server and worker,
PostgreSQL and Chromium. Rust 1.99.0, wasm-tools 1.264.0, Node 26.8.1,
jco 1.43.0, componentize-py 0.26.0, SDK 0.15.0, `rustmation:node@0.2.0`.
No network grants. Default execution limits: 30 s, 128 MiB memory, 32 MiB
input/output and 1 billion fuel; metadata: 100 ms and 10 million fuel.
Tenant uploads: 24 MiB. Compilation is separate from execution and can take
minutes on a cold debug host, particularly for embedded language runtimes.
This is a functional check, not a throughput or resource-exhaustion benchmark.

## Results

Use the [reproduction commands](README.md#repeat-the-checks). Each row passed
unless identified as unsupported. The scripts print fresh digests and run IDs;
binary hashes can vary across toolchains and paths.

| Check | Expected and observed |
|---|---|
| `verify.py` in starter release `v1.0.0` | Generated three renamed projects outside the checkout with `Welcome` as default. Raw and packed CLI calls preserved both objects, applied `Hi` overrides and rejected numeric greetings. |
| `probe starters` | Each bundle uploaded disabled, appeared only after enable, disappeared on disable and returned on re-enable. Saved and reopened Start → plugin flows all returned `[{"message":"Hi Ada","name":"Ada"}]` on `main`. |
| `probe browser` | On first install the open picker stayed empty; a reload showed v1 without a service restart. Chromium saved `{"mode":"custom","prefix":"Welcome","uppercase":true}` and reopened it. The worker returned `WELCOME ADA`. Whitespace in the UI and missing prefix via API both saved but failed execution with `Custom prefix is required`. |
| `probe browser`, upgrades | v2 persisted and returned `extras:[{"name":"language","value":"en"}]`. The unknown v3 control produced one label and zero inputs (custom rendering unsupported). The v1 draft retained its original qualified kind and digest and no v2 field. `{"mode":"standard","prefix":"Welcome","uppercase":false}` still returned `Hello Ada`. |
| `probe isolation` | Invalid kind lists and null field metadata failed upload without catalog changes. Same Hello bytes ran under directory and qualified tenant kinds. Tenant two saw only the directory kind, no tenant packages. Six concurrent/repeated directory calls returned `greeting: directory` on the configured output. |
| `probe state` | Six calls with concurrency three each reported guest static `call: 1`. |
| `probe missing` / `probe restored` | Worker without the directory component failed validation with `unknown node type example.hello`; after worker restart with the component, execution returned `greeting: Hello`. |
| `contract.py` | Corrupt bytes and core module failed component parsing, WASI import failed linking, duplicate and reserved kinds failed registration. Invalid field accepted on baseline, rejected after fix. A dynamic-port control run succeeded after each failure. Both `.wormation-plugin` and `.rmplugin` wrappers ran. |
| `probe isolation` and `contract.py` | Denied HTTP, explicit trap, 512 MiB allocation and fuel exhaustion failed the affected runs. The same worker completed a valid run after each. No direct WASI access. |
| `cargo test -p wormation-plugin-host` and `just test-db` | Missing signature, changed digest and modified manifest rejected under an explicit trusted key. Valid signature accepted. Database refused grants outside requests and cross-tenant access. HTTP fixture checked credential origin and redaction. |
| Prior artifact | In a clean `v0.14.0` checkout run `just plugin-example`; pass its `target/plugins/hello.wasm` to the current `plugin test --items` with the starter input. Both objects retained their fields and gained `greeting: Hello`. This verifies that artifact, not every older ABI. |

The same fixed `vite build` served the entire browser experiment. The SHA-256
of the sorted asset path → SHA-256 map (`assets()` in `verify.py`) before and
after was `c91ef2836f9d8d249ec9434bda96e52c8b5f3abb24a5c8aebf44f457b50ac772`.

## Component SHA-256

```text
7ef97a5d3ca9c40da5e7eadd312eba8bdafcc8779099d2a93cc9bd2fbfdb823a  rust_demo
8015264f3c73c1ef53ab3923eee31d1f272b78302b4283c15c7730dfe60b1e4c  js_demo
dfc2714db70485c90791fa2f929e139d190272ab120b782bd48034a9af333881  py_demo
6d81f33ddaf7794a4213489fd1ee14231091a0fc680e03ea43499b5f59d9cb33  default
c56d47240099baa14c66de4a115e61e30262debb04149cbd8667ee9b3a94909f  compound
38358bf64270aed6ec290c4f54534d75db73635075450f6206dda68eb9c69924  unknown
3281e7dde874207877869a1910fe3f9ea6073fd068410f04adb61f4162da24b2  malformed
096c70b7d98a4bb0565f76012751e04ad50bebde8aa1fcab655c0601164bb6cf  reserved
a22e93bfa2da7c63c64c24d12a1236f8f3b78705082914eaed77f26baa609ee6  duplicate
a6302348385909d7eb0bf55780a4de7cfa95ccaf5cee845917e28b84c823bac4  hello
4471146d672cd31eeb05f83e91c6e3f4a264cf570fbddaa08ce95b86a0f0ec32  hello-v0.14.0
b803fe438e557e1759911f2b4cdabccca8a971405846a924e3206b10cbdb2890  contract before state probe
91b8aa71ccb0acac920f8c4114d100750622b2ebd290fc1e536bad3a53a673f8  contract with state probe
```
