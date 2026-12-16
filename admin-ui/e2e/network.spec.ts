import { createSocket } from 'node:dgram'
import { once } from 'node:events'
import { readFile } from 'node:fs/promises'
import { createServer } from 'node:https'
import { createClient } from '@connectrpc/connect'
import { createGrpcWebTransport } from '@connectrpc/connect-web'
import { expect, test } from '@playwright/test'
import { AuthService } from '../src/gen/wormation/v1/auth_pb'
import { FlowService } from '../src/gen/wormation/v1/flow_pb'
import { DataSide, RunService } from '../src/gen/wormation/v1/run_pb'
import { VersionService } from '../src/gen/wormation/v1/version_pb'

test('save, reopen and run approved Network Diagnostics v1 checks', async ({ page, baseURL }) => {
  test.skip(process.env.E2E_NETWORK !== '1' || process.env.E2E_VERSIONED !== '1')
  if (!baseURL) throw new Error('Missing fixture URL')
  const dir = process.env.E2E_RUNTIME
  const https = createServer({ cert: await readFile(`${dir}/network.crt`), key: await readFile(`${dir}/network.key`) }, (req, res) => {
    if (req.url !== '/domain/example.test') return res.writeHead(404).end()
    res.end('{"objectClassName":"domain","ldhName":"example.test","status":["active"]}')
  })
  const dns = createSocket('udp4')
  dns.on('message', (query, peer) => {
    query.writeUInt16BE(0x8180, 2)
    query.writeUInt16BE(1, 6)
    dns.send(Buffer.concat([query, Buffer.from('c00c000100010000003c00047f000001', 'hex')]), peer.port, peer.address)
  })
  dns.bind(18474, '127.0.0.1')
  await once(dns, 'listening')
  https.listen(18475, '::')
  await once(https, 'listening')
  try {
    const transport = createGrpcWebTransport({ baseUrl: baseURL })
    const account = { email: 'smoke@example.test', password: 'browser-smoke-password' }
    const { token } = await createClient(AuthService, transport).login(account)
    const caller = { headers: { Authorization: `Bearer ${token}`, 'x-wormation-node-versions': '1' } }
    const runs = createClient(RunService, transport)
    const flows = createClient(FlowService, transport)
    const bundleJson = await readFile('../examples/node-smoke-tests/57-network-health.json', 'utf8')
    const { flowIds: [flowId] } = await createClient(VersionService, transport).importBundle({ bundleJson }, caller)
    await page.goto(`/flows/${flowId}`)
    await page.getByLabel('Email', { exact: true }).fill(account.email)
    await page.getByLabel('Password', { exact: true }).fill(account.password)
    await page.getByRole('button', { name: 'Sign in', exact: true }).click()
    await page.getByRole('button', { name: 'Execute', exact: true }).click()
    const latest = async () => (await runs.listRuns({ flowId }, caller)).runs[0]
    await expect.poll(async () => (await latest())?.status, { timeout: 15000 }).toBe('succeeded')
    const { flow } = await flows.getFlow({ id: flowId }, caller)
    for (const id of ['dns', 'ping', 'tls', 'tcp', 'rdap']) {
      expect(flow?.nodes.find(n => n.id === id)?.behaviorVersion).toBe(1)
      const { itemsJson } = await runs.getNodeData({ runId: (await latest())?.id, nodeId: id, side: DataSide.OUTPUT }, caller)
      // Some hosts silently drop even local ICMP echo. A missing reply is data.
      if (id === 'ping' && itemsJson.includes('"timeout"')) {
        expect(JSON.parse(itemsJson)).toMatchObject([{ network: { operation: id, status: 'timeout', ok: false, details: { reachable: false } } }])
      } else {
        expect(JSON.parse(itemsJson)).toMatchObject([{ network: { operation: id, status: 'success', ok: true } }])
      }
      await page.reload()
      await page.locator('.rm-node').filter({ hasText: `Check ${id}` }).locator('.node-tile').dblclick()
      await expect(page.locator(`#${id}-operation`)).toBeVisible()
      await expect(page.locator(`#${id}-recordType`)).toHaveCount(id === 'dns' ? 1 : 0)
      await expect(page.locator(`#${id}-warningDays`)).toHaveCount(id === 'tls' ? 1 : 0)
    }
  } finally {
    dns.close()
    https.close()
  }
})
