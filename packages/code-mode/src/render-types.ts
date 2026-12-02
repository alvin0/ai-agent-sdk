import type { ExperimentalNestedToolDescriptor } from '@alvin0/ai-agent-sdk-core/agent'
import type { CodeModeExecutor } from './types.ts'

type RenderOptions = Pick<CodeModeExecutor, 'callStyle'> & { readonly maxBytes?: number }
type Schema = Record<string, unknown>
type Render = (schema: unknown) => string
const bytes = (text: string) => new TextEncoder().encode(text).length
const header = 'declare const tools: {\n'
const footer = '};'
const object = (value: unknown): value is Schema => typeof value === 'object' && value !== null && !Array.isArray(value)
const comment = (text: string) => text.replaceAll('*/', '* /').replace(/\s+/gu, ' ')
const key = (name: string) => /^[A-Za-z_$][\w$]*$/u.test(name) ? name
  : "'" + JSON.stringify(name).slice(1, -1).replaceAll("'", "\\'") + "'"

function reference(root: Schema, ref: string): unknown {
  if (!/^#\/(?:\$defs|definitions)\//u.test(ref)) return undefined
  let target: unknown = root
  for (const segment of ref.slice(2).split('/')) {
    const name = segment.replaceAll('~1', '/').replaceAll('~0', '~')
    if (!object(target) || !Object.hasOwn(target, name)) return undefined
    target = target[name]
  }
  return target
}

function objectType(schema: Schema, render: Render): string {
  const required = new Set<unknown>(Array.isArray(schema.required) ? schema.required : [])
  const properties = object(schema.properties) ? schema.properties : {}
  const members = Object.entries(properties).map(([name, field]) => ({ name, type: render(field) }))
  const fields = members.map(({ name, type }) => key(name) + (required.has(name) ? ': ' : '?: ') + type)
  const extra = schema.additionalProperties
  if (!fields.length) return 'Record<string, ' + (extra === false ? 'never' : render(extra)) + '>'
  // Only an explicit extra-property schema earns an index signature. The JSON Schema default
  // (extras allowed, untyped) would add `[key: string]: unknown` to nearly every object: tokens
  // the model pays for on every round with nothing to act on.
  if (object(extra)) {
    // A string index also covers explicit properties, whose types can differ from the extras.
    const types = [...new Set([render(extra), ...members.map(member => member.type)])]
    if (Object.keys(properties).some(name => !required.has(name))) types.push('undefined')
    fields.push('[key: string]: ' + types.join(' | '))
  }
  return '{ ' + fields.join('; ') + ' }'
}

function namedType(type: unknown, schema: Schema, render: Render): string {
  switch (type) {
    case 'number': case 'integer': return 'number'
    case 'string': case 'boolean': case 'null': return type
    case 'array': return 'Array<' + render(schema.items) + '>'
    case 'object': return objectType(schema, render)
    default: return 'unknown'
  }
}

function schemaType(root: Schema, limit: number): string {
  const active = new Set<Schema>()
  let visits = 0
  function render(value: unknown): string {
    if (++visits > limit) throw tooLarge
    if (!object(value) || active.has(value) || active.size >= 64) return 'unknown'
    active.add(value)
    const result = renderSchema(value, root, render)
    active.delete(value)
    if (result.length > limit) throw tooLarge
    return result
  }
  return render(root)
}

function renderSchema(schema: Schema, root: Schema, render: Render): string {
  if (typeof schema.$ref === 'string') return render(reference(root, schema.$ref))
  if (Array.isArray(schema.enum)) return schema.enum.map(value => JSON.stringify(value)).join(' | ') || 'never'
  if (Array.isArray(schema.type)) return schema.type.map(type => namedType(type, schema, render)).join(' | ')
  return namedType(schema.type, schema, render)
}

const tooLarge = Symbol('entry exceeds budget')

function byteLimit(value: number) {
  if (!Number.isSafeInteger(value) || value < 0) throw new RangeError('maxBytes must be a nonnegative safe integer')
  return value
}

function entry(
  tool: ExperimentalNestedToolDescriptor, limit: number, style: CodeModeExecutor['callStyle'],
): string | undefined {
  try {
    const input = schemaType(tool.parameters, limit)
    const output = tool.output === 'declared' && tool.outputSchema ? schemaType(tool.outputSchema, limit) : 'unknown'
    const result = style === 'direct' ? output : 'Promise<' + output + '>'
    const hint = output === 'unknown' ? ' /* output shape unknown: inspect a sample first */' : ''
    return '  /** ' + comment(tool.description) + ' */\n  ' + key(tool.name) + '(input: ' + input
      + '): ' + result + ';' + hint + '\n'
  } catch (error) {
    if (error !== tooLarge) throw error
    return undefined
  }
}

function omission(names: readonly string[], room: number): string {
  if (!names.length) return ''
  const full = '  /* Omitted: ' + names.join(', ') + ' */\n'
  if (bytes(full) <= room) return full
  const short = '  /* Omitted ' + String(names.length) + ' tools */\n'
  return bytes(short) <= room ? short : ''
}

/** Render whole TypeScript declarations within a UTF-8 byte budget (default 24 KiB). */
export function renderCodeModeTypes(
  descriptors: readonly ExperimentalNestedToolDescriptor[], options: RenderOptions = {},
): string {
  const limit = byteLimit(options.maxBytes ?? 24 * 1024)
  let room = limit - bytes(header + footer)
  if (room < 0) return ''
  const entries = descriptors.map(tool => entry(tool, limit, options.callStyle))
  const sizes = entries.map(text => text === undefined ? Infinity : bytes(text))
  if (sizes.reduce((a, b) => a + b, 0) <= room) return header + entries.join('') + footer
  const omitted = new Set(descriptors.map((_, i) => i))
  const names = descriptors.map(tool => comment(key(tool.name)))
  let body = ''
  for (const [i, text] of entries.entries()) {
    if (text === undefined || sizes[i]! > room) continue
    const remaining = [...omitted].filter(index => index !== i).map(index => names[index]!)
    const note = omission(remaining, room)
    if (sizes[i]! + bytes(note) > room) continue
    omitted.delete(i)
    room -= sizes[i]!
    body += text
  }
  return header + body + omission([...omitted].map(i => names[i]!), room) + footer
}
