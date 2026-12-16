import { buildSchema, isObjectType, parse, validate } from 'graphql'
import { describe, expect, it } from 'vitest'
import { insertField, operation, pack, unpack } from './request'

describe('GraphQL requests', () => {
  it('keeps extension fields, quotes and variable templates when editing a document', () => {
    const input = { query: 'query {\n  product(id: "42") { name }\n}', variables: { id: '{{ $json.id }}' }, extensions: { trace: true } }
    const form = unpack(JSON.stringify(input))
    if (!form) throw new Error('Expected structured mode')
    expect(JSON.parse(pack(form))).toEqual(input)
    expect(unpack('{"query":"{ name }","variables":{"id":{{ $json.id }}}}')).toBeUndefined()
    expect(unpack('{{ $json.request }}')).toBeUndefined()
  })

  it('identifies the actual operation before deciding whether to confirm', () => {
    const query = 'query Read { a } mutation Write { b }'
    expect(operation(JSON.stringify({ query, operationName: 'Write' })).operation).toBe('mutation')
    for (const invalid of [query, 'subscription { a }', 'query A { a } mutation A { b }', ''])
      expect(() => operation(JSON.stringify({ query: invalid }))).toThrow()
  })

  it('inserts into the nested selection containing the cursor, never a sibling operation', () => {
    const schema = buildSchema('type Query { product: Product } type Product { name: String related: Product }')
    const type = schema.getType('Product')
    if (!isObjectType(type)) throw new Error('Missing fixture')
    const field = type.getFields().name
    if (!field) throw new Error('Missing field')
    const source = 'query A { product { related { __typename } } } query B { product { name } }'
    const result = insertField(schema, 'Product', field, source, source.indexOf('__typename'), 'A')
    expect(result).toMatch(/related \{ __typename\s+name/)
    expect(validate(schema, parse(result))).toEqual([])
  })
})
