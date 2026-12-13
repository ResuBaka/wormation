import { createServer } from 'node:http'
import { Code, createClient } from '@connectrpc/connect'
import { createGrpcWebTransport } from '@connectrpc/connect-web'
import { expect, test } from '@playwright/test'

import { AssistantPurpose, AssistantService } from '../src/gen/wormation/v1/assistant_pb'
import { AuthService } from '../src/gen/wormation/v1/auth_pb'
import { CredentialService } from '../src/gen/wormation/v1/credential_pb'
import { FlowService } from '../src/gen/wormation/v1/flow_pb'
import { TeamService } from '../src/gen/wormation/v1/team_pb'

test('configure the tenant assistant, use the chosen model, and disable it', async ({ page, baseURL }) => {
  if (!baseURL) throw new Error('Missing test base URL')
  const provider = createServer(async (request, response) => {
    if (request.method === 'GET' && request.url === '/v1/models') {
      response.writeHead(200, { 'Content-Type': 'application/json' })
      response.end(JSON.stringify({ data: [{ id: 'budget-model' }] }))
      return
    }
    let raw = ''
    for await (const chunk of request) raw += chunk
    const body: unknown = JSON.parse(raw)
    if (request.url !== '/v1/chat/completions' || typeof body !== 'object'
      || body === null || !('model' in body) || body.model !== 'budget-model') {
      response.writeHead(400).end()
      return
    }
    response.writeHead(200, { 'Content-Type': 'application/json' })
    response.end(JSON.stringify({ choices: [{ message: { content: '{"answer":"Budget model reply"}' } }] }))
  })
  await new Promise<void>((resolve) => provider.listen(0, '127.0.0.1', resolve))
  try {
    const address = provider.address()
    if (typeof address !== 'object' || !address) throw new Error('Missing provider address')
    const transport = createGrpcWebTransport({ baseUrl: baseURL })
    const account = { email: 'smoke@example.test', password: 'browser-smoke-password' }
    const auth = createClient(AuthService, transport)
    const login = await auth.login(account)
    const caller = { headers: { Authorization: `Bearer ${login.token}` } }
    const assistant = createClient(AssistantService, transport)
    const team = createClient(TeamService, transport)
    const tenantName = 'Assistant settings workspace'
    const { tenantId } = await team.createTenant({ name: tenantName, slug: 'assistant-settings' }, caller)
    await team.switchTenant({ tenantId }, caller)
    const editorEmail = 'assistant-editor@example.test'
    const { token } = await team.invite({ email: editorEmail, role: 'editor' }, caller)
    await team.redeemInvitation({ token, displayName: 'Assistant editor', password: account.password })
    const editor = await auth.login({ email: editorEmail, password: account.password })
    const editorCaller = { headers: { Authorization: `Bearer ${editor.token}` } }
    const { flow } = await createClient(FlowService, transport).saveFlow({
      flow: { name: 'Assistant settings test', nodes: [{ id: 'start', type: 'trigger.start' }] },
    }, caller)
    if (!flow) throw new Error('Missing assistant test flow')
    const { credential } = await createClient(CredentialService, transport).createCredential({
      name: 'Assistant test provider',
      type: 'openAiApi',
      fields: { apiKey: 'fixture-only', baseUrl: `http://127.0.0.1:${address.port}/v1`, model: 'credential-default' },
    }, caller)
    if (!credential) throw new Error('Missing assistant test credential')
    await expect(assistant.saveAssistantSettings({
      settings: { enabled: true, credentialId: credential.id, model: ' ' },
    }, caller)).rejects.toMatchObject({ code: Code.InvalidArgument })

    await page.goto('/flows')
    await page.getByLabel('Email', { exact: true }).fill(account.email)
    await page.getByLabel('Password', { exact: true }).fill(account.password)
    await page.getByRole('button', { name: 'Sign in', exact: true }).click()
    await page.getByRole('button', { name: 'Active tenant: Default', exact: true }).click()
    await page.getByRole('menuitemradio', { name: tenantName, exact: true }).click()
    await expect(page.getByRole('button', { name: `Active tenant: ${tenantName}`, exact: true })).toBeVisible()
    await page.goto('/admin/settings/flow-assistant')
    const toggle = page.getByRole('switch', { name: 'Enable Flow assistant' })
    await expect(toggle).not.toBeChecked()
    await toggle.click()
    const save = page.getByRole('button', { name: 'Save settings' })
    await expect(save).toBeDisabled()
    await page.getByRole('combobox', { name: 'AI provider credential' }).click()
    await page.getByRole('option', { name: 'Assistant test provider' }).click()
    await page.getByRole('button', { name: 'Find models' }).click()
    await page.getByRole('combobox', { name: 'Available models' }).click()
    await page.getByRole('option', { name: 'budget-model', exact: true }).click()
    await save.click()
    await expect(page.getByText('Flow assistant settings saved')).toBeVisible()
    expect((await assistant.getAssistantSettings({}, editorCaller)).settings?.model).toBe('budget-model')
    await expect(assistant.saveAssistantSettings({
      settings: { enabled: false },
    }, editorCaller)).rejects.toMatchObject({ code: Code.PermissionDenied })
    const originalTenant = await auth.login(account)
    expect((await assistant.getAssistantSettings({}, {
      headers: { Authorization: `Bearer ${originalTenant.token}` },
    })).settings?.enabled).toBe(false)

    const flowUrl = `/flows/${flow.id}`
    await page.goto(flowUrl)
    const assistantButton = page.getByRole('button', { name: 'Flow assistant', exact: true })
    await expect(assistantButton).toHaveText('')
    await assistantButton.click()
    await page.getByRole('dialog', { name: 'Flow assistant' }).getByRole('combobox').click()
    await page.getByRole('option', { name: 'Write an expression' }).click()
    await page.getByRole('textbox', { name: 'Message to assistant' }).fill('Help me write an expression')
    await page.getByRole('button', { name: 'Ask assistant' }).click()
    await expect(page.getByText('Budget model reply')).toBeVisible()

    await page.goto('/admin/settings/flow-assistant')
    await expect(toggle).toBeChecked()
    await toggle.click()
    await save.click()
    await expect(page.getByText('Flow assistant settings saved')).toBeVisible()
    const result = assistant.chat({ draft: flow, prompt: 'Help me edit this flow', purpose: AssistantPurpose.EDIT }, caller)
    await expect(result[Symbol.asyncIterator]().next()).rejects.toMatchObject({ code: Code.FailedPrecondition })
    await page.goto(flowUrl)
    await expect(page.getByRole('textbox', { name: 'Flow name' })).toHaveValue(flow.name)
    await expect(assistantButton).toHaveCount(0)

    await page.goto('/admin/settings/flow-assistant')
    await expect(page.getByRole('textbox', { name: 'Default model' })).toHaveValue('budget-model')
    await expect(page.getByRole('combobox', { name: 'AI provider credential' })).toHaveText('Assistant test provider')
    await toggle.click()
    await save.click()
    await expect(page.getByText('Flow assistant settings saved')).toBeVisible()
    await page.goto(flowUrl)
    await expect(assistantButton).toBeVisible()
  } finally {
    provider.close()
  }
})
