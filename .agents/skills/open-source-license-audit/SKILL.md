---
name: open-source-license-audit
description: Audit Wormation releases, branches or local changes for MIT compatibility, open-source license compliance, missing third-party attributions, Lucide/Feather or brand icon licensing, and UI versus Docker notice drift. Use for questions about redistribution, NOTICE files or MPL source availability.
---

# Audit shipped notices

Review only unless asked to edit. Identify the revision, local changes and target images. Compare the actual distribution with its inputs; a green allowlist alone cannot establish compliance.

Start with `git rev-parse HEAD`, `git status --short` and the target architecture.
Report each finding as **revision / target / component@version / SPDX / evidence path and observation / obligation / impact / proposed fix**.
List unverified checks explicitly, including unavailable images. Assign uncertain artwork or theme rights to the release maintainer and block the affected distribution pending written clearance.
Never refresh a baseline to clear an unexplained difference.

Run `node --test scripts/licenses/model.test.mjs` for clean and broken distributions.
With dependencies fetched, use `node scripts/licenses/generate.mjs --check --target amd64 --out "$scratch/amd64"` and repeat for `arm64` under a fresh temporary directory.
The amd64 snapshot and arm64 digest pins are review inputs. After an approved change run `just licenses-generate`, inspect both architectures, then repeat `just licenses` and `bash docker/check-notices.sh` against newly loaded images.

| Area | Inspect and reproduce |
|---|---|
| Ownership | Compare `LICENSE`, `Cargo.toml`, `cargo metadata --locked --format-version 1` and the three workspace package.json files. Check new source headers. |
| Rust and Code guest | Run `just licenses`. Compare `cargo tree --locked -e normal,no-proc-macro --target x86_64-unknown-linux-gnu -p wormation-server` and worker; use `wasm32-wasip2` for `wormation-code-plugin`. Inspect each changed crate's license and NOTICE alongside `manifest_path`, including sibling clarifications in `scripts/licenses/generate.mjs`. |
| Web and docs | Compare `pnpm -C admin-ui licenses list --prod --json`, `pnpm -r licenses list --json`, Vite chunk inventory and CSS imports. Review `admin-ui/src/components/ui`, `docs/supplemental-ui/README.md` and the provenance notes in `docs/modules/setup/pages/licenses.adoc`. |
| Artwork | Run `pnpm -C admin-ui icons:check`. Compare `admin-ui/node_modules/@lucide/vue/LICENSE` byte for byte with `admin-ui/public/licenses/lucide.txt` and the manifest text. Require Lucide ISC, Cole Bemis MIT **and** the derived-icon list. Trace new `src/lib/brand-icons/svg` paths and `resource-icons/emoji.json` entries; check ownership, adaptations and non-endorsement notice. |
| Distribution | Run `just licenses-check` (includes mutation tests). Compare `/licenses` and `admin-ui/public/licenses/` with `bash docker/check-notices.sh` on locally loaded Bake images. Check Dockerfiles and nginx 404 behavior. Inspect Debian `/usr/share/doc/*/copyright` and Alpine `apk info -a` separately. |

## Decide by obligation

- MIT, ISC, BSD, Unicode, BlueOak, Zlib and BSL: preserve applicable attribution, full terms and disclaimers. Check BSD non-endorsement and Zlib alteration rules. Record permissive alternatives for OR; satisfy both sides of AND.
- Apache-2.0: retain applicable patent and license terms, LLVM exception where used, verbatim NOTICE and modification notices. Verify the text in binary and container distributions.
- MPL-2.0 only: identify covered files and exact corresponding source URL, including local modifications. An unmodified separate crate can coexist with MIT; escalate missing sources or copied code. Check dual-license choices.
- CDLA-Permissive-2.0 is a data exception only for `webpki-root-certs`. Retain 0BSD, MIT-0, CC0 and Unlicense terms. Flag unknown, proprietary or unapproved copyleft dependencies. Check OS GPL/LGPL source and relinking obligations separately.

Lead with blockers: incompatible terms, missing text or attribution, then release drift. For each cite package, version, license, path, evidence and fix. List passed checks and gaps, including unavailable images. Distinguish engineering evidence from legal judgment; seek legal review for uncertain rights.
