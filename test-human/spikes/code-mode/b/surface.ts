import { parse } from '../../../../node_modules/.pnpm/acorn@8.18.0/node_modules/acorn/dist/acorn.mjs'
import { createProgramTool, RESEARCH_QUICKJS_ENTRY } from '../../../../samples/programmatic-tools/program-tool.ts'
import { fixture } from './fixture.ts'

export const allow = ['list_rows', 'get_row', 'list_owners', 'customer_credit']
const options = { ecmaVersion: 'latest', allowAwaitOutsideFunction: true, allowReturnOutsideFunction: true } as const

export function normalize(raw: string) {
  const fence = /^\s*```(?:js|javascript|ts|typescript)?\s*\n([\s\S]*?)\n?\s*```\s*$/i.exec(raw)
  const code = fence ? fence[1] : raw
  const wrap = (shape, body) => ({ shape, fenced: !!fence, body })
  try {
    const ast = parse(code, options)
    const last = ast.body.at(-1)
    if (last?.type === 'ExpressionStatement') {
      const expr = code.slice(last.expression.start, last.expression.end)
      if (ast.body.length === 1 && last.expression.type === 'ArrowFunctionExpression' && last.expression.async)
        return wrap('async-arrow', 'return await (' + expr + ')();')
      return wrap('last-expression', code.slice(0, last.start) + 'return (' + expr + ');')
    }
    return wrap(last?.type === 'ReturnStatement' ? 'body-return' : 'statement-body', code)
  } catch { return wrap('unparsed', code) }
}

function tsType(s) {
  if (!s) return 'unknown'
  if (Array.isArray(s.type)) return s.type.map(type => tsType({ ...s, type })).join(' | ')
  if (s.type === 'array') return 'Array<' + tsType(s.items) + '>'
  if (s.type === 'object') {
    const fields = Object.entries(s.properties ?? {}).map(([name, schema]) =>
      name + (s.required?.includes(name) ? '' : '?') + ': ' + tsType(schema))
    return fields.length ? '{ ' + fields.join('; ') + ' }' : 'Record<string, never>'
  }
  return ({ integer: 'number', number: 'number', string: 'string', boolean: 'boolean', null: 'null' })[s.type] ?? 'unknown'
}

export function surface(defs, arm, mode = arm === 'ON-TYPED' ? 'normalize' : 'strict') {
  const base = createProgramTool({ quickjsEntry: RESEARCH_QUICKJS_ENTRY, executor: 'async', limits: { wallMs: fixture.limits.wallClockMs } })
  if (mode === 'strict' && arm === 'ON-JSON') return base
  const signatures = defs.filter(t => allow.includes(t.name)).map(t =>
    '  ' + t.name + '(args: ' + tsType(t.parameters) + '): Promise<' + tsType(t.experimentalOutputSchema) + '>;')
  const typed = arm === 'ON-TYPED'
  const prelude = typed ? 'const tools = Object.freeze(Object.fromEntries(TOOLS.map(({name}) => [name, args => callTool(name, args)])));\n' : ''
  return { ...base, ...(typed ? {
    description: 'Use async JavaScript to page, filter, join or aggregate many tool results before answering. Await tools.<name>(args). Calls run one at a time. Return JSON using a body with return, async arrow, or final expression. Code fences accepted. callTool(name,args), callToolResult and loadResult also available.\ndeclare const tools: {\n' + signatures.join('\n') + '\n};',
    parameters: { ...base.parameters, properties: { code: { type: 'string', description: 'JavaScript source' } } },
  } : {}), execute({ code }, context) {
    return base.execute({ code: prelude + (mode === 'normalize' ? normalize(code).body : code) }, context)
  } }
}
