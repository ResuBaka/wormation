import { createServer } from 'node:http'

const items = Array.from({ length: 25 }, (_, index) => `fixture-row-${index + 1}`)

createServer(async (request, response) => {
  if (request.method === 'POST' && ['/mcp', '/v1/chat/completions'].includes(request.url)) {
    let raw = ''
    for await (const chunk of request) raw += chunk
    const body = JSON.parse(raw)
    const send = value => response.writeHead(200, { 'Content-Type': 'application/json' }).end(JSON.stringify(value))
    if (request.url === '/mcp') {
      const result = { resultType: 'complete', ttlMs: 0, cacheScope: 'private' }
      if (body.method === 'server/discover') {
        Object.assign(result, { supportedVersions: ['2026-07-28'], capabilities: { tools: {} } })
      } else if (body.method === 'tools/list') {
        result.tools = [{ name: 'lookup', description: 'Check the order status', inputSchema: { type: 'object', required: ['order'], properties: { order: { type: 'integer' } } } }]
      } else if (body.method === 'tools/call' && body.params.name === 'lookup' && body.params.arguments.order === 8) {
        result.content = [{ type: 'text', text: 'Ready to collect' }]
      } else return response.writeHead(400).end()
      return send({ jsonrpc: '2.0', id: body.id, result })
    }
    const call = (name, args) => ({ tool_calls: [{ id: `step-${name}`, type: 'function', function: { name, arguments: JSON.stringify(args) } }] })
    const last = body.messages.at(-1)
    let message
    if (last.content === 'Unrelated ticket') {
      message = { content: '{"status":"No lookup needed"}' }
    } else if (last.role === 'user') {
      const loader = body.tools.find(t => t.function.name === 'load_skill')
      if (!loader) return response.writeHead(400).end()
      const [skill] = JSON.parse(loader.function.description.split('Available skills: ')[1])
      message = call('load_skill', { id: skill.id })
    } else if (last.content.includes('Use find_order')) {
      message = call(JSON.parse(last.content)[0].bindings.find_order, { order: 8 })
    } else if (last.content.includes('Ready to collect')) {
      message = { content: '{"status":"Ready to collect"}' }
    } else return response.writeHead(400).end()
    return send({ choices: [{ message }], usage: { prompt_tokens: 8, completion_tokens: 4 } })
  }
  if (request.method === 'GET' && request.url?.startsWith('/oauth/authorize')) {
    const parsed = new URL(request.url, 'http://127.0.0.1')
    const redirectUri = parsed.searchParams.get('redirect_uri')
    const state = parsed.searchParams.get('state')
    const method = parsed.searchParams.get('code_challenge_method')
    if (!redirectUri || !state || method !== 'S256') {
      response.writeHead(400).end('invalid oauth authorize request')
      return
    }
    const target = new URL(redirectUri)
    target.searchParams.set('code', 'mock-auth-code')
    target.searchParams.set('state', state)
    response.writeHead(302, { Location: target.toString() }).end()
    return
  }
  if (request.method === 'POST' && request.url === '/oauth/token') {
    let raw = ''
    for await (const chunk of request) raw += chunk
    const params = new URLSearchParams(raw)
    const accept = request.headers.accept ?? ''
    const grantType = params.get('grant_type')
    const validAuthCode = grantType === 'authorization_code' && params.get('code') === 'mock-auth-code'
    const validRefresh = grantType === 'refresh_token' && params.get('refresh_token') === 'fixture-refresh-token'
    if (
      !accept.includes('application/json')
      || (!validAuthCode && !validRefresh)
      || params.get('client_secret') !== 'mock-client-secret'
    ) {
      response.writeHead(401, { 'Content-Type': 'application/json' }).end(JSON.stringify({ error: 'invalid_grant' }))
      return
    }
    response.writeHead(200, { 'Content-Type': 'application/json' }).end(JSON.stringify({
      access_token: 'fixture-valid-token',
      refresh_token: 'fixture-refresh-token',
      token_type: 'Bearer',
      expires_in: 3600,
    }))
    return
  }
  if (request.method === 'GET' && request.url === '/auth-check') {
    const ok = request.headers.authorization === 'Bearer fixture-valid-token'
    response.writeHead(ok ? 204 : 401).end()
    return
  }
  if (request.method === 'GET' && request.url === '/error-with-body') {
    response.writeHead(404, { 'Content-Type': 'text/plain' }).end('private upstream response body')
    return
  }
  if (request.method !== 'GET' || request.url !== '/items') {
    response.writeHead(404).end()
    return
  }
  response.writeHead(200, { 'Content-Type': 'application/json' }).end(JSON.stringify(items))
}).listen(Number(process.env.E2E_FIXTURE_PORT), '127.0.0.1')
