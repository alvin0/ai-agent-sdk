import type { ToolDefinition } from './definition.ts'
import { captureProgramGrants, MAX_PROGRAM_CALLS, type ExperimentalProgramGrant } from './nested.ts'
import { arrayData, capturedMethod, objectValue, ownData } from '../../capability/common/data.ts'

type Limits = Readonly<Record<string, number>>

export interface ExperimentalCodeModeProvider {
  readonly id: string
  /** Effective defaults that a session may narrow. */
  readonly limits?: Limits
  createTool(input: { readonly name: string; readonly limits?: Limits; readonly prelude?: string }): ToolDefinition
}

export interface ExperimentalCodeModeScope {
  readonly allow?: readonly string[]
  readonly maxCalls?: number
  readonly exposure?: 'both' | 'code-only'
  readonly limits?: Limits
}

export interface ExperimentalCodeModeConfig extends ExperimentalCodeModeScope {
  readonly provider?: ExperimentalCodeModeProvider
  readonly toolName?: string
}

function fields(value: object, allowed: readonly string[]): void {
  if (Reflect.ownKeys(value).some(key => typeof key !== 'string' || !allowed.includes(key))) {
    throw new TypeError('Unsupported experimentalCodeMode option')
  }
}

function limitsOf(raw: unknown): Limits {
  const obj = objectValue(raw)
  const entries = Object.keys(obj).map(key => {
    const n = ownData(obj, key)
    if (typeof n !== 'number' || !Number.isSafeInteger(n) || n < 1) throw new TypeError('Invalid code mode limit')
    return [key, n] as const
  })
  return Object.freeze(Object.fromEntries(entries))
}

export function captureCodeProvider(raw: unknown): ExperimentalCodeModeProvider | undefined {
  if (raw === undefined) return undefined
  const obj = objectValue(raw)
  const id = ownData(obj, 'id')
  if (typeof id !== 'string' || !id) throw new TypeError('Invalid code mode provider id')
  const limits = ownData(obj, 'limits', false)
  const createTool: ExperimentalCodeModeProvider['createTool'] = capturedMethod(obj, 'createTool')
  return Object.freeze({ id, createTool, ...limits === undefined ? {} : { limits: limitsOf(limits) } })
}

const scopeKeys = ['allow', 'maxCalls', 'exposure', 'limits']
function allowedTools(raw: unknown) {
  if (raw === undefined) return {}
  const allow = arrayData(raw, 64)
  if (allow.some(name => typeof name !== 'string' || !name)) throw new TypeError('Invalid code mode allow')
  return { allow: allow as readonly string[] }
}

function callCap(raw: unknown) {
  if (raw === undefined) return {}
  if (typeof raw !== 'number' || !Number.isSafeInteger(raw) || raw < 1 || raw > MAX_PROGRAM_CALLS) {
    throw new TypeError('Invalid code mode maxCalls')
  }
  return { maxCalls: raw }
}

function scopeOf(obj: object): ExperimentalCodeModeScope {
  const exposure = ownData(obj, 'exposure', false)
  if (exposure !== undefined && exposure !== 'both' && exposure !== 'code-only') throw new TypeError('Invalid exposure')
  const limits = ownData(obj, 'limits', false)
  return Object.freeze({ ...allowedTools(ownData(obj, 'allow', false)), ...callCap(ownData(obj, 'maxCalls', false)),
    ...exposure ? { exposure } : {}, ...limits === undefined ? {} : { limits: limitsOf(limits) } })
}

export function codeModeField<T>(value: T | undefined): { experimentalCodeMode?: T } {
  return value === undefined ? {} : { experimentalCodeMode: value }
}

export function captureSessionCodeMode(raw: unknown) {
  if (raw === false || raw === undefined) return raw
  const obj = objectValue(raw)
  fields(obj, scopeKeys)
  return scopeOf(obj)
}

export function captureAgentCodeMode(raw: unknown): true | ExperimentalCodeModeConfig | undefined {
  if (raw === true || raw === undefined) return raw
  const obj = objectValue(raw)
  fields(obj, [...scopeKeys, 'toolName', 'provider'])
  const provider = captureCodeProvider(ownData(obj, 'provider', false))
  const toolName = ownData(obj, 'toolName', false)
  if (toolName !== undefined && (typeof toolName !== 'string' || !toolName)) throw new TypeError('Invalid toolName')
  return Object.freeze({ ...scopeOf(obj), ...provider ? { provider } : {}, ...toolName ? { toolName } : {} })
}

export function bindCodeMode(runtime: ExperimentalCodeModeProvider | undefined,
  config: true | ExperimentalCodeModeConfig | undefined) {
  if (config === undefined) return undefined
  const agent = config === true ? {} : config
  const provider = agent.provider ?? runtime
  if (!provider) throw Object.assign(new TypeError('Code mode requires an executor provider'),
    { code: 'CODE_MODE_EXECUTOR_MISSING' })
  return Object.freeze({ ...agent, provider })
}

function narrowLimits(base: Limits, overrides: Limits = {}): Limits {
  for (const [key, value] of Object.entries(overrides)) {
    if (!Object.hasOwn(base, key) || value > base[key]!) throw new TypeError('Session widens code mode limit ' + key)
  }
  return Object.freeze({ ...base, ...overrides })
}

export function resolveCodeMode(runtime: ExperimentalCodeModeProvider | undefined,
  agent: true | ExperimentalCodeModeConfig | undefined, session: false | ExperimentalCodeModeScope | undefined,
  catalog: { readonly names: readonly string[]; readonly defaults: readonly string[] }) {
  const base = bindCodeMode(runtime, agent)
  if (session === false) return undefined
  if (!base) {
    if (session !== undefined) throw new TypeError('Session cannot enable code mode')
    return undefined
  }
  const name = base.toolName ?? 'run_code'
  const grant = narrowerGrant(name, base, session ?? {}, catalog)
  const limits = narrowLimits({ ...base.provider.limits, ...base.limits }, session?.limits)
  const tool = base.provider.createTool({ name, limits })
  if (tool.name !== name) throw new TypeError('Code mode provider returned the wrong tool name')
  return { tool, grant }
}

function defaultExposure(base: ExperimentalCodeModeConfig) {
  return base.exposure ?? 'code-only'
}

function widensExposure(exposure: ExperimentalCodeModeScope['exposure'], base: ExperimentalCodeModeConfig) {
  return exposure === 'both' && defaultExposure(base) === 'code-only'
}

// `defaults` holds only the agent's and session's own tools: skill and team tools stay with the
// model, because code-only would otherwise hide `activate_skill` or team control from it.
function narrowerGrant(tool: string, base: ExperimentalCodeModeConfig, session: ExperimentalCodeModeScope,
  { names, defaults }: { readonly names: readonly string[]; readonly defaults: readonly string[] },
): ExperimentalProgramGrant {
  if (names.includes(tool)) throw new TypeError('Code mode tool name already exists: ' + tool)
  const allowed = base.allow ?? defaults
  const allow = session.allow ?? allowed
  const cap = base.maxCalls ?? MAX_PROGRAM_CALLS
  const maxCalls = session.maxCalls ?? cap
  const exposure = session.exposure ?? defaultExposure(base)
  if (allow.some(name => !allowed.includes(name)) || maxCalls > cap
    || widensExposure(exposure, base)) throw new TypeError('Session widens code mode access')
  const grant = Object.freeze({ tool, allow: Object.freeze([...allow]), maxCalls, exposure })
  captureProgramGrants([grant])
  return grant
}
