import type { ExperimentalNestedToolDescriptor } from '@alvin0/ai-agent-sdk-core/agent'
type Schema = Readonly<Record<string, any>>
const key = (name: string) => /^[A-Za-z_$][\w$]*$/.test(name) ? name : JSON.stringify(name)

function typeOf(schema: Schema = {}, root = schema, seen = new Set<string>()): string {
  if (typeof schema.$ref === 'string') {
    const ref = schema.$ref
    if (!ref.startsWith('#/$defs/') || seen.has(ref)) return 'unknown'
    const target = ref.slice(2).split('/').reduce((node, part) =>
      node?.[part.replace(/~1/g, '/').replace(/~0/g, '~')], root)
    return target ? typeOf(target, root, new Set([...seen, ref])) : 'unknown'
  }
  if (Array.isArray(schema.enum)) return schema.enum.map(x => JSON.stringify(x)).join(' | ') || 'never'
  if (Array.isArray(schema.type)) return schema.type.map(type => typeOf({...schema, type}, root, seen)).join(' | ')
  switch (schema.type) {
    case 'integer': case 'number': return 'number'
    case 'string': case 'boolean': case 'null': return schema.type
    case 'array': return 'Array<' + typeOf(schema.items, root, seen) + '>'
    case 'object': {
      const members = Object.entries(schema.properties ?? {}).map(([name, prop]) =>
        key(name) + (schema.required?.includes(name) ? '' : '?') + ': ' + typeOf(prop as Schema, root, seen))
      if (!members.length) return schema.additionalProperties === false ? 'Record<string, never>' : 'Record<string, unknown>'
      return '{ ' + members.join('; ') + ' }'
    }
    default: return 'unknown'
  }
}
export function renderCodeModeTypes(descriptors: readonly ExperimentalNestedToolDescriptor[]) {
  return ['declare const tools: {', ...descriptors.flatMap(d => [
    '  /** ' + d.description.replaceAll('*/', '* /').replace(/\s+/g, ' ') + ' */',
    '  ' + key(d.name) + '(input: ' + typeOf(d.parameters) + '): Promise<'
      + (d.output === 'declared' && d.outputSchema ? typeOf(d.outputSchema) : 'unknown') + '>;',
  ]), '};'].join('\n')
}

export function syntheticCatalog() {
  const rows = []
  for (const resource of ['issue','pull_request','deployment','build','release','incident','ticket','milestone']) {
    for (const action of ['search','list','count','export','audit','summarize']) {
      rows.push({
        name: action + '-' + resource, description: 'Retrieve the ' + action + ' view of repository ' + resource + ' records. Use the continuation cursor to resume a previous query.',
        parameters: { type: 'object', additionalProperties: false, required: ['repository','owner'],
          $defs: {range: {type:'object', properties:{since:{type:'string'},until:{type:'string'}}}},
          properties: {
            owner:{type:'string',description:'Account that owns the repository.'},
            repository:{type:'string',description:'Repository slug within the owner namespace.'},
            state:{type:'string',enum:['open','closed','all']}, labels:{type:'array',items:{type:'string'}},
            updated:{$ref:'#/$defs/range'}, limit:{type:'integer',minimum:1,maximum:100}, cursor:{type:'string'},
            includeArchived:{type:'boolean'},
          }}, output:'unknown' as const,
      })
    }
  }
  return rows
}
