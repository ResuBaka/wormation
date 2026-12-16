import { createClient } from '@connectrpc/connect'
import { createGrpcWebTransport } from '@connectrpc/connect-web'
import { expect, test } from '@playwright/test'
import { AuthService } from '../src/gen/wormation/v1/auth_pb'
import { CredentialService } from '../src/gen/wormation/v1/credential_pb'
import { FlowService } from '../src/gen/wormation/v1/flow_pb'
import { DataSide, RunService } from '../src/gen/wormation/v1/run_pb'

for (const [kind, name] of [['postgres', 'PostgreSQL'], ['mysql', 'MySQL'], ['mariadb', 'MariaDB']] as const) {
  test(`write and bind SQL in ${name}`, async ({ page, baseURL }) => {
    if (!baseURL) throw new Error('Missing fixture URL')
    const transport = createGrpcWebTransport({ baseUrl: baseURL })
    const account = { email: 'smoke@example.test', password: 'browser-smoke-password' }
    const { token } = await createClient(AuthService, transport).login(account)
    const caller = { headers: { Authorization: `Bearer ${token}` } }
    const flows = createClient(FlowService, transport)
    const runs = createClient(RunService, transport)
    const port = process.env[`E2E_${kind.toUpperCase()}_PORT`]
    const pg = kind === 'postgres'
    const { credential } = await createClient(CredentialService, transport).createCredential({
      name: `${name} SQL test`, type: pg ? 'postgres' : 'mysql',
      fields: { host: '127.0.0.1', port: port || '12345', database: 'orders', username: 'fixture', password: 'fixture', tls: 'disable' },
    }, caller)
    const config = { credential: credential?.id, operation: 'query', sql: 'SELECT 1', sqlVersion: 1, sqlMode: 'once', parameters: ['{{ $json.value }}'], extra: 'preserve' }
    const { flow } = await flows.saveFlow({ flow: {
      name: `Edit SQL ${name}`, nodes: [{ id: 'start', type: 'trigger.start', configJson: '{}' },
        { id: 'db', type: `integration.${kind}`, x: 290, configJson: JSON.stringify(config) }], edges: [{ from: 'start', to: 'db' }],
    } }, caller)
    if (!flow) throw new Error('Missing test flow')
    await page.emulateMedia({ colorScheme: pg ? 'dark' : 'light' })
    await page.goto(`/flows/${flow.id}`)
    await page.getByLabel('Email', { exact: true }).fill(account.email)
    await page.getByLabel('Password', { exact: true }).fill(account.password)
    await page.getByRole('button', { name: 'Sign in', exact: true }).click()
    await page.locator('.rm-node').filter({ hasText: name }).locator('.node-tile').dblclick()
    const opener = page.getByRole('button', { name: 'Expand editor' })
    await opener.press('Enter')
    const dialog = page.getByRole('dialog', { name: `${name} SQL` })
    const sql = dialog.locator('.cm-content')
    await sql.press('ControlOrMeta+a')
    await page.keyboard.insertText('SEL')
    await sql.press('Control+Space')
    await expect(dialog.getByRole('option').first()).toBeVisible()
    await sql.press('Escape')
    await expect(dialog).toBeVisible()
    await page.setViewportSize({ width: 390, height: 844 })
    await dialog.getByText('Browse schema').press('Enter')
    await expect(dialog.getByText('Apply to node')).toBeInViewport()
    await dialog.getByLabel(pg ? 'Schema' : 'Database', { exact: true }).fill('odd.name')
    await dialog.getByLabel('Table or view', { exact: true }).fill('or"`der')
    await sql.press('ControlOrMeta+a')
    await dialog.getByText('Insert relation').press('Enter')
    await expect(sql).toHaveText(pg ? '"odd.name"."or""`der"' : '`odd.name`.`or"``der`')
    await sql.press('ControlOrMeta+z')
    await expect(sql).toHaveText('SEL')
    const example = pg ? 'SELECT $1::text AS value' : 'SELECT ? AS value'
    await sql.press('ControlOrMeta+a')
    await page.keyboard.insertText(example)
    const execute = dialog.getByRole('button', { name: 'Execute', exact: true })
    const input = dialog.getByLabel('Test input', { exact: true })
    await input.fill('[]')
    await expect(execute).toBeDisabled()
    await input.fill('{"value":"editor sample"}')
    await execute.click()
    const results = dialog.getByRole('region', { name: 'SQL results' })
    if (port) {
      await expect(results.getByText('editor sample', { exact: true })).toBeVisible({ timeout: 15000 })
      await input.fill('{"value":"second sample"}')
      await expect(results).toContainText('changed since execution')
      await execute.click()
      await expect(results.getByText('second sample', { exact: true })).toBeVisible({ timeout: 15000 })
    } else {
      await expect(results.getByRole('alert')).toBeVisible({ timeout: 15000 })
    }
    await expect(execute).toBeEnabled()
    await dialog.getByText('Cancel', { exact: true }).click()
    await opener.press('Enter')
    await expect(sql).toHaveText('SELECT 1')
    await sql.press('ControlOrMeta+a')
    await page.keyboard.insertText(example)
    await dialog.getByText('Apply to node').press('Enter')
    await expect(opener).toBeFocused()
    await page.setViewportSize({ width: 1440, height: 900 })
    await page.getByRole('button', { name: 'Save draft*', exact: true }).click()
    await expect(page.getByRole('button', { name: 'Save draft', exact: true })).toBeVisible()
    const { flow: saved } = await flows.getFlow({ id: flow.id }, caller)
    const db = saved?.nodes.find(n => n.id === 'db')
    if (!saved || !db) throw new Error('Missing SQL node')
    expect(JSON.parse(db.configJson)).toMatchObject({ ...config, sql: example })
    if (!port) return
    async function run() {
      const { runId } = await runs.startRun({ flowId: flow?.id, draft: saved, inputJson: '{"value":"sample"}' }, caller)
      await expect.poll(async () => (await runs.getRun({ runId }, caller)).state?.run?.status, { timeout: 10000 }).toBe('succeeded')
      return JSON.parse((await runs.getNodeData({ runId, nodeId: 'db', side: DataSide.OUTPUT }, caller)).itemsJson)
    }
    expect(await run()).toEqual([{ value: 'sample' }])
    db.configJson = JSON.stringify({ ...config, operation: 'execute', sql: `INSERT INTO sample_rows (label) VALUES (${pg ? '$1' : '?'})` })
    expect(await run()).toEqual([{ rowsAffected: 1 }])
  })
}
