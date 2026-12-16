import {
  getNamedType, getOperationAST, isCompositeType, isRequiredArgument, Kind, parse,
  TypeInfo, visit, visitWithTypeInfo, type GraphQLField, type GraphQLSchema,
} from 'graphql'

export function objectJson(text: string): Record<string, unknown> {
  const value: unknown = JSON.parse(text)
  if (!value || typeof value !== 'object' || Array.isArray(value)) throw new Error('Expected a JSON object')
  return Object.fromEntries(Object.entries(value))
}

export function unpack(body: string) {
  try {
    const { query = '', variables = {}, operationName = '', ...extra } = objectJson(body)
    if (typeof query !== 'string' || typeof operationName !== 'string' ||
        !variables || typeof variables !== 'object' || Array.isArray(variables) ||
        query.includes('{{') || operationName.includes('{{')) return
    return { query, variables: JSON.stringify(variables, null, 2), operationName, extra }
  } catch {
    return
  }
}

export function pack(form: NonNullable<ReturnType<typeof unpack>>) {
  const { query, operationName, extra, variables } = form
  const prefix = JSON.stringify({ ...extra, query, operationName: operationName || undefined })
  // Keep the text intact while editing, including unquoted HTTP template expressions.
  return `${prefix.slice(0, -1)},"variables":${variables || '{}'}}`
}

export function operation(body: string) {
  const form = unpack(body)
  if (!form || body.includes('{{')) throw new Error('Provide a concrete request with no unresolved expressions.')
  const doc = parse(form.query)
  const operations = doc.definitions.filter(d => d.kind === Kind.OPERATION_DEFINITION)
  const selected = getOperationAST(doc, form.operationName || undefined)
  if (!selected || (operations.length > 1 && operations.some(d => !d.name)) ||
      operations.filter(d => d.name?.value === selected.name?.value).length !== 1)
    throw new Error('Select one uniquely named operation.')
  if (selected.operation === 'subscription') throw new Error('Subscriptions require a streaming transport.')
  return selected
}

export function insertField(schema: GraphQLSchema, parent: string, field: GraphQLField<unknown, unknown>,
  source: string, cursor: number, operationName: string) {
  const args = field.args.filter(isRequiredArgument).map(arg => `${arg.name}: $${arg.name}`)
  const selection = isCompositeType(getNamedType(field.type)) ? ' { __typename }' : ''
  const text = field.name + (args.length ? `(${args.join(', ')})` : '') + selection
  if (!source.trim()) {
    const kind = schema.getQueryType()?.name === parent ? 'query' : schema.getMutationType()?.name === parent ? 'mutation' : ''
    if (!kind) throw new Error('Start with a field from Query or Mutation.')
    return `${kind} {\n  ${text}\n}`
  }
  const doc = parse(source)
  const selected = getOperationAST(doc, operationName || undefined)
  if (!selected) throw new Error('Select an operation first.')
  const info = new TypeInfo(schema)
  const ranges: { start: number; end: number }[] = []
  visit(selected, visitWithTypeInfo(info, {
    SelectionSet(node) {
      if (info.getParentType()?.name === parent && node.loc) ranges.push(node.loc)
    },
  }))
  const target = ranges.length === 1 ? ranges[0] : ranges.reverse().find(r => r.start < cursor && cursor < r.end)
  if (!target) throw new Error(`Place the cursor in a ${parent} selection first.`)
  const pos = target.end - 1
  return `${source.slice(0, pos)}\n  ${text}\n${source.slice(pos)}`
}
