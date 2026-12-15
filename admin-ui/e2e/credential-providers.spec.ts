import { readFile } from 'node:fs/promises'
import { join } from 'node:path'
import { Code, createClient } from '@connectrpc/connect'
import { createGrpcWebTransport } from '@connectrpc/connect-web'
import { expect, test } from '@playwright/test'
import { AuthService } from '../src/gen/wormation/v1/auth_pb'
import { CredentialService } from '../src/gen/wormation/v1/credential_pb'
import { PluginService, type PluginVersion } from '../src/gen/wormation/v1/plugin_pb'
import { TeamService } from '../src/gen/wormation/v1/team_pb'
import { releaseTestTenants } from './tenant-fixture'

// Built by plugin-adobe-commerce/fixtures/build-shared.sh. No shop or real keys needed.
const bundles = process.env.E2E_PROVIDER_BUNDLES
if (bundles) releaseTestTenants('provider-isolation')
test('Commerce and order sync require independent credential grants', async ({ baseURL }) => {
  test.skip(!bundles, 'Set E2E_PROVIDER_BUNDLES to the shared Commerce fixture directory')
  if (!baseURL || !bundles) throw new Error('Missing fixture configuration')
  test.setTimeout(90000)
  const transport = createGrpcWebTransport({ baseUrl: baseURL })
  const auth = createClient(AuthService, transport)
  const plugins = createClient(PluginService, transport)
  const credentials = createClient(CredentialService, transport)
  const team = createClient(TeamService, transport)
  const { token } = await auth.login({ email: 'smoke@example.test', password: 'browser-smoke-password' })
  const caller = { headers: { Authorization: `Bearer ${token}` } }
  async function upload(name: string, user = caller) {
    const data: unknown = JSON.parse(await readFile(join(bundles ?? '', `${name}.wormation-plugin`), 'utf8'))
    if (!data || typeof data !== 'object' || !('manifest' in data) || !('component' in data)
      || typeof data.component !== 'string') throw new Error(`Invalid bundle: ${name}`)
    const { plugin } = await plugins.uploadPlugin({
      manifestJson: JSON.stringify(data.manifest), component: Buffer.from(data.component, 'base64'),
    }, user)
    if (!plugin) throw new Error('Missing installed version')
    return plugin
  }
  function identity(p: PluginVersion) { return { package: p.package, version: p.version } }
  function activate(p: PluginVersion) {
    return {
      ...identity(p), enabled: true, hosts: p.requestedHosts,
      approvedTypes: p.credentialRequests.map(r => r.id),
    }
  }
  const missing = { code: Code.FailedPrecondition }
  await expect(upload('order-sync')).rejects.toMatchObject(missing)
  const provider = await upload('adobe-commerce-credentials')
  expect(provider.credentialProvider).toBe(true)
  expect(provider.kinds).toHaveLength(0)
  await expect(plugins.setPluginActivation(activate(provider), caller)).rejects.toThrow()
  const commerce = await upload('adobe-commerce')
  const sync = await upload('order-sync')
  for (const consumer of [commerce, sync]) {
    expect(consumer.providerPin).toBe(provider.providerPin)
    expect(consumer.credentialRequests).toHaveLength(2)
    await plugins.setPluginActivation(activate(consumer), caller)
  }
  const inspect = () => plugins.inspectPluginRemoval({ ...identity(provider), digest: provider.digest }, caller)
  expect((await inspect()).dependentPackages).toBe(2n)
  await expect(plugins.deletePlugin(identity(provider), caller)).rejects.toThrow()
  async function remove(consumer: PluginVersion) {
    const { installation } = await plugins.listPluginCredentials(identity(consumer), caller)
    await plugins.deletePlugin({ ...identity(consumer), installation }, caller)
  }
  for (const [index, request] of commerce.credentialRequests.entries()) {
    const oauth = request.strategy.startsWith('OAuth')
    const fields: Record<string, string> = oauth
      ? { origin: 'https://example.com/instance', client_id: 'fixture', client_secret: 'fixture-secret' }
      : { origin: 'https://shop.example.com', token: 'fixture-token', store_code: 'de' }
    const { credential } = await credentials.createCredential({ name: request.label, type: request.id, fields }, caller)
    if (!credential) throw new Error('Missing credential')
    const access = async () => (await credentials.listCredentials({}, caller)).credentials
      .find(c => c.id === credential.id)?.linkedPluginTypes
    async function change(grant: boolean, acknowledgeUnsigned = true) {
      const { installation, candidates } = await plugins.listPluginCredentials(identity(sync), caller)
      const candidate = candidates.find(c => c.id === credential?.id)
      if (!candidate) throw new Error('Missing shared provider candidate')
      expect(candidate.sourcePackage).toBe(commerce.package)
      expect(candidate.reason).toBe('')
      await plugins.setPluginActivation({
        ...activate(sync), installation, acknowledgeUnsigned,
        changes: [{ id: candidate.id, revision: candidate.revision, targetType: candidate.targetType, grant }],
      }, caller)
    }
    expect(await access()).toEqual([request.id])
    await expect(change(true, false)).rejects.toThrow()
    await change(true)
    expect(await access()).toHaveLength(2)
    expect((await inspect()).dependentCredentials).toBe(1n)
    await change(false)
    expect(await access()).toEqual([request.id])
    if (index === commerce.credentialRequests.length - 1) {
      await change(true)
      await remove(commerce)
      expect(await access()).toHaveLength(1)
      expect(await access()).not.toContain(request.id)
      expect((await inspect()).dependentCredentials).toBe(1n)
      await expect(remove(sync)).rejects.toThrow()
    }
    await credentials.deleteCredential({ id: credential.id }, caller)
  }
  await remove(sync)
  const { tenantId } = await team.createTenant({ slug: 'provider-isolation', name: 'Provider isolation' }, caller)
  const other = await auth.login({ email: 'smoke@example.test', password: 'browser-smoke-password' })
  const second = { headers: { Authorization: `Bearer ${other.token}` } }
  await team.switchTenant({ tenantId }, second)
  await expect(upload('order-sync', second)).rejects.toMatchObject(missing)
  await plugins.deletePlugin(identity(provider), caller)
})
