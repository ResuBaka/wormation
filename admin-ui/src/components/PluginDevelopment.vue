<script setup lang="ts">
import { ArrowUpRight, FileCode, GitBranch, PackageOpen } from '@lucide/vue'
import CodeSnippet from '@/components/CodeSnippet.vue'
import { docsUrl } from '@/lib/docs'

const templates = [
  { language: 'Rust', slug: 'rust', source: 'src/lib.rs' },
  { language: 'JavaScript', slug: 'javascript', source: 'guest.js' },
  { language: 'Python', slug: 'python', source: 'guest.py' },
]
const resources = [
  { title: 'First plugin tutorial', url: docsUrl('plugin-tutorial') },
  { title: 'WASM plugin reference', url: docsUrl('plugins') },
  { title: 'Release Action', url: 'https://github.com/wormation/plugin-release-action' },
  { title: 'Agent skills', url: 'https://github.com/wormation/agent-skills' },
]
const manifest = `id = "format"
version = "1.0.0"
kinds = ["acme.format"]
hosts = []
http_credential = false`

const build = `sh build.sh
python3 check.py
wormation-server plugin pack \\
  --manifest manifest.toml \\
  --component plugin.wasm \\
  --output format-1.0.0.wormation-plugin
wormation-server plugin test format-1.0.0.wormation-plugin \\
  --items items.json --config config.json`
const release = `git tag v1.0.0
git push origin v1.0.0`
</script>

<template>
  <article class="@container max-w-4xl space-y-6 leading-relaxed [overflow-wrap:anywhere] [&_p]:text-muted-foreground [&_p_code]:text-foreground [&_strong]:font-medium [&_strong]:text-foreground">
    <header class="space-y-2">
      <h2 class="text-xl font-semibold tracking-tight">
        Build and publish a plugin
      </h2>
      <p>Package one or more workflow nodes as a WebAssembly component and a manifest. The templates include a working node, sample inputs, tests and a GitHub release workflow.</p>
      <nav
        aria-label="Plugin development resources"
        class="flex flex-wrap gap-x-5 gap-y-2 pt-1"
      >
        <a
          v-for="resource in resources"
          :key="resource.url"
          :href="resource.url"
          target="_blank"
          rel="noopener noreferrer"
          class="inline-flex items-center gap-1 font-medium text-primary hover:underline"
        >
          {{ resource.title }} <ArrowUpRight class="size-3.5" />
        </a>
      </nav>
    </header>

    <section class="space-y-3">
      <h3 class="font-semibold text-base">
        1. Choose a starter
      </h3>
      <p>Open a repository and choose <strong>Use this template</strong> on GitHub. Clone your new repository and open the source file shown below.</p>
      <div class="grid gap-3 @lg:grid-cols-3">
        <a
          v-for="template in templates"
          :key="template.slug"
          :href="`https://github.com/wormation/plugin-hello-${template.slug}`"
          target="_blank"
          rel="noopener noreferrer"
          class="group flex items-center gap-3 rounded-lg border bg-card p-3 transition-colors hover:border-primary/50 hover:bg-accent"
        >
          <FileCode class="size-5 shrink-0 text-primary" />
          <span class="flex-1">
            <strong class="block">{{ template.language }}</strong>
            <code class="text-xs text-muted-foreground">{{ template.source }}</code>
          </span>
          <ArrowUpRight class="size-4 text-muted-foreground group-hover:text-primary" />
        </a>
      </div>
    </section>

    <section class="space-y-3 border-t pt-5">
      <h3 class="font-semibold text-base">
        2. Define your node
      </h3>
      <div class="grid items-start gap-4 @2xl:grid-cols-2">
        <div class="space-y-3">
          <p>Choose a package ID and a unique node kind. In this example, <code>format</code> exports <code>acme.format</code>. Match <code>kinds</code> to the identifiers in the source descriptors. For Rust, update the package name and version in <code>Cargo.toml</code> too.</p>
          <p>Set the editor name, description, fields and ports. Implement <code>execute</code> and update the test fixtures. Remove the Postman Echo demo if your node runs offline. Request only the hosts and credentials it needs.</p>
          <p>
            For a tenant integration, declare <code>credential_types</code> and <code>credential_bindings</code>
            in the manifest. The worker authenticates <code>http-fetch</code> without exposing secrets to your node.
            <a
              class="underline"
              :href="`${docsUrl('plugins')}#plugin-credentials`"
              target="_blank"
              rel="noopener noreferrer"
            >See the credential example</a>.
          </p>
        </div>
        <CodeSnippet
          language="toml"
          file="manifest.toml"
          :code="manifest"
        />
      </div>
    </section>

    <section class="space-y-3 border-t pt-5">
      <h3 class="font-semibold text-base">
        3. Build and test
      </h3>
      <p>Push your changes to run the template’s GitHub Actions checks without a local compiler. To test locally, install the tools listed in the template README, put <code>wormation-server</code> on your PATH and run these commands from the repository root.</p>
      <CodeSnippet
        language="shell"
        file="Build, package and test"
        :code="build"
      />
      <p>Choose <strong>Upload package</strong> above and select the <code>.wormation-plugin</code> file. In <strong>Installed → Manage capabilities</strong>, review the grants and enable the version. Add the node after Start in a draft flow and check its output.</p>
    </section>

    <section class="space-y-3 border-t pt-5">
      <h3 class="font-semibold text-base">
        4. Publish to the Marketplace
      </h3>
      <p>Use a public GitHub repository. Add the <code>wormation-plugin</code> topic under <strong>About</strong>. Enable Actions and allow the included <code>.github/workflows/release.yml</code> workflow to write repository contents.</p>
      <p>Commit and push the tested source and manifest. Tag that commit with <code>v</code> followed by the exact manifest version, without build metadata.</p>
      <CodeSnippet
        language="shell"
        file="Publish version 1.0.0"
        :code="release"
      />
      <p>Check the Actions summary for the release link and SHA-256 hashes. The published release should have exactly one plugin asset: <code>format-1.0.0.wormation-plugin</code>. Search <strong>Marketplace → Versions</strong> and preview the tag. Search results can take ten minutes to refresh.</p>
      <p>For updates, increment the manifest version and publish a new tag. A suffix such as <code>-rc.1</code> creates a prerelease. The default workflow produces unsigned bundles; use a trusted signing pipeline if your tenant requires signatures.</p>
    </section>

    <section class="space-y-3 rounded-lg border bg-muted/30 p-4">
      <h3 class="font-semibold">
        Distribute privately
      </h3>
      <div class="flex gap-3">
        <GitBranch class="mt-1 size-4 shrink-0" />
        <p><strong>Private Git:</strong> Commit the bundle as a regular file at <code>dist/plugin.wormation-plugin</code> before tagging the commit. The release workflow does not commit this file. Register the HTTPS URL and package ID under <strong>Private sources → Add Git source</strong>, then refresh versions.</p>
      </div>
      <div class="flex gap-3">
        <PackageOpen class="mt-1 size-4 shrink-0" />
        <p><strong>Direct upload:</strong> Share the bundle and its SHA-256 hash with a tenant administrator. They can verify the file and choose <strong>Upload package</strong> without registering a repository.</p>
      </div>
    </section>
  </article>
</template>
