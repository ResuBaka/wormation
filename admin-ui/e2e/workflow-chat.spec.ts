import { randomUUID } from 'node:crypto'

import { create } from '@bufbuild/protobuf'
import { Code, createClient } from '@connectrpc/connect'
import { createGrpcWebTransport } from '@connectrpc/connect-web'
import { expect, test } from '@playwright/test'

import { AuthService } from '../src/gen/wormation/v1/auth_pb'
import { DataPolicy, FlowEdgeSchema, FlowNodeSchema, FlowService } from '../src/gen/wormation/v1/flow_pb'
import { DataSide, RunService } from '../src/gen/wormation/v1/run_pb'
import { TeamService } from '../src/gen/wormation/v1/team_pb'
import { VersionService } from '../src/gen/wormation/v1/version_pb'
import { ChatTurnStatus, WorkflowChatService } from '../src/gen/wormation/v1/workflow_chat_pb'

test('published workflow chat persists replies and isolates participants and errors', async ({ page, baseURL }) => {
  test.setTimeout(75_000)
  if (!baseURL) throw new Error('Workflow Chat requires a Playwright base URL')
  const transport = createGrpcWebTransport({ baseUrl: baseURL })
  const auth = createClient(AuthService, transport)
  const flows = createClient(FlowService, transport)
  const versions = createClient(VersionService, transport)
  const runs = createClient(RunService, transport)
  const chat = createClient(WorkflowChatService, transport)
  const team = createClient(TeamService, transport)
  const account = { email: 'smoke@example.test', password: 'browser-smoke-password' }
  const login = await auth.login(account)
  if (!login.user) throw new Error('Expected the signed-in user')
  const caller = { headers: { Authorization: `Bearer ${login.token}` } }
  const expectedTenantId = login.user.tenantId
  const listRequest = { expectedTenantId }
  const name = 'Chat reply fixture'
  const trigger = create(FlowNodeSchema, { id: 'chat', type: 'trigger.conversation', configJson: '{}' })
  const reply = (text: string) => create(FlowNodeSchema, { id: 'reply', type: 'core.conversationReply', configJson: JSON.stringify({ text }) })
  const edge = (from: string, to: string) => create(FlowEdgeSchema, { from, to })
  const saved = await flows.saveFlow({
    flow: { name, nodes: [trigger, reply('Received {{ $json.message }} / {{ $json.conversationId }}')], edges: [edge('chat', 'reply')], settings: { dataPolicy: DataPolicy.NONE } },
  }, caller)
  if (!saved.flow) throw new Error('Expected the saved chat workflow')
  const flow = saved.flow
  const flowId = flow.id
  const publication = await versions.publishFlow({ flowId, expectedDraftVersion: flow.draftVersion }, caller)
  if (!publication.flow) throw new Error('Expected the published chat workflow')
  const active = { flowId, expectedPublishedVersion: publication.flow.publishedVersion }
  expect((await chat.listChatWorkflows(listRequest, caller)).workflows).not.toContainEqual(expect.objectContaining({ id: flowId }))
  await versions.setFlowActive({ ...active, enabled: true }, caller)

  await page.goto('/chat')
  await page.getByLabel('Email', { exact: true }).fill(account.email)
  await page.getByLabel('Password', { exact: true }).fill(account.password)
  await page.getByRole('button', { name: 'Sign in', exact: true }).click()
  const workflowPicker = page.getByRole('combobox', { name: 'Workflow', exact: true })
  await expect(workflowPicker).toBeEnabled()
  await workflowPicker.click()
  await page.getByRole('option', { name, exact: true }).click()
  const message = page.getByRole('textbox', { name: 'Message', exact: true })
  const send = page.getByRole('button', { name: 'Send', exact: true })
  await message.fill('first')
  await send.click()
  const transcript = page.getByRole('log', { name: 'Chat transcript' })
  await expect(transcript.getByText(/^Received first/)).toBeVisible()
  const conversationId = new URL(page.url()).pathname.split('/').at(-1)
  if (!conversationId) throw new Error('Expected the conversation ID in the URL')
  await expect(transcript.getByText(`Received first / ${conversationId}`)).toBeVisible()
  await message.fill('second')
  await send.click()
  await expect(transcript.getByText(`Received second / ${conversationId}`)).toBeVisible()
  await page.reload()
  await expect(transcript.getByText(`Received first / ${conversationId}`)).toBeVisible()
  await expect(transcript.getByText(`Received second / ${conversationId}`)).toBeVisible()
  const { runs: executed } = await runs.listRuns({ flowId }, caller)
  expect(executed).toHaveLength(2)
  for (const run of executed) {
    const data = await runs.getNodeData({ runId: run.id, nodeId: 'reply', side: DataSide.OUTPUT }, caller)
    expect(data.dataDiscarded).toBe(true)
  }

  const another = { email: 'other-chat-operator@example.test', password: 'browser-operator-password' }
  const { token } = await team.invite({ email: another.email, role: 'operator' }, caller)
  await team.redeemInvitation({ token, displayName: 'Another operator', password: another.password })
  const otherSession = await auth.login(another)
  const outsider = { headers: { Authorization: `Bearer ${otherSession.token}` } }
  const get = { expectedTenantId, conversationId }
  const next = {
    expectedTenantId,
    target: { case: 'conversationId' as const, value: conversationId },
    messageId: randomUUID(),
    message: 'third',
  }
  expect((await chat.listConversations(listRequest, outsider)).conversations).toEqual([])
  await expect(chat.getConversation(get, outsider)).rejects.toMatchObject({ code: Code.NotFound })
  await expect(chat.sendChatMessage(next, outsider)).rejects.toMatchObject({ code: Code.NotFound })
  await expect(chat.getConversation({ ...get, expectedTenantId: randomUUID() }, caller)).rejects.toMatchObject({ code: Code.FailedPrecondition })

  const failing = await flows.saveFlow({
    flow: { ...flow, nodes: [trigger, reply('{{ privateFixtureError() }}')] },
    expectedDraftVersion: flow.draftVersion,
  }, caller)
  if (!failing.flow) throw new Error('Expected the saved failing workflow')
  await versions.publishFlow({ ...active, expectedDraftVersion: failing.flow.draftVersion }, caller)
  const accepted = await chat.sendChatMessage(next, caller)
  expect(await chat.sendChatMessage(next, caller)).toEqual(accepted)
  await expect(transcript.getByText('The workflow could not reply.')).toHaveCount(0)
  await page.reload()
  await expect(transcript.getByText('The workflow could not reply.')).toBeVisible()
  await expect(transcript).not.toContainText('privateFixtureError')
  expect((await runs.listRuns({ flowId }, caller)).runs).toHaveLength(3)

  const waiting = await flows.saveFlow({
    flow: {
      ...failing.flow,
      nodes: [trigger, create(FlowNodeSchema, { id: 'wait', type: 'core.wait', configJson: '{"amount":1,"unit":"days"}' }), reply('Late reply')],
      edges: [edge('chat', 'wait'), edge('wait', 'reply')],
    },
    expectedDraftVersion: failing.flow.draftVersion,
  }, caller)
  if (!waiting.flow) throw new Error('Expected the saved waiting workflow')
  const waitingPublication = await versions.publishFlow({
    flowId,
    expectedDraftVersion: waiting.flow.draftVersion,
    expectedPublishedVersion: failing.flow.draftVersion,
  }, caller)
  if (!waitingPublication.flow) throw new Error('Expected the published waiting workflow')
  await chat.sendChatMessage({ ...next, messageId: randomUUID(), message: 'cancel this' }, caller)
  await expect(chat.sendChatMessage({ ...next, messageId: randomUUID() }, caller)).rejects.toMatchObject({ code: Code.FailedPrecondition })
  const { runs: latest } = await runs.listRuns({ flowId, limit: 1 }, caller)
  if (!latest[0]) throw new Error('Expected the run to cancel')
  await runs.cancelRun({ runId: latest[0].id }, caller)
  await expect.poll(async () => (await chat.getConversation(get, caller)).turns.at(-1)?.status).toBe(ChatTurnStatus.CANCELLED)
  await page.reload()
  await expect(transcript.getByText('The workflow run was cancelled.')).toBeVisible()
  await versions.setFlowActive({ flowId, expectedPublishedVersion: waitingPublication.flow.publishedVersion, enabled: false }, caller)
  await expect(chat.sendChatMessage({ ...next, messageId: randomUUID() }, caller)).rejects.toMatchObject({ code: Code.FailedPrecondition })
  expect((await chat.getConversation(get, caller)).turns).toHaveLength(4)
})
