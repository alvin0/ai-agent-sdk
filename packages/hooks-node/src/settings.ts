import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import {
  HOOK_EVENT_NAMES, type HookEventName, type HookRegistration, type HooksConfig,
} from '@alvin0/ai-agent-sdk-core/agent'
import { commandHook } from './command.ts'
import { createHttpHook } from './http.ts'
import { HookHandlerError, isObject, parseObject, timeoutMs, type HookDiagnostic } from './protocol.ts'

export interface LoadHooksSettingsOptions {
  readonly files: readonly string[]
  readonly projectDir?: string
  readonly onDiagnostic?: (diagnostic: HookDiagnostic) => void
}

const eventNames: ReadonlySet<string> = new Set(HOOK_EVENT_NAMES)
const eventAliases = new Map<string, HookEventName>()

type Report = (message: string) => void
const projectDirToken = '${HOOK_PROJECT_DIR}'

function expandProjectDir(text: string, projectDir: string): string {
  return text.replaceAll(projectDirToken, () => projectDir)
}

function matcherFor(value: unknown): string | RegExp {
  if (value === undefined || value === '' || value === '*') return '*'
  if (typeof value !== 'string') throw new HookHandlerError('matcher must be a string')
  if (/^[A-Za-z0-9_ ,|\-]+$/.test(value)) {
    const names = value.split(/[,|]/).map(name => name.trim()).filter(Boolean)
    return [...new Set(names)].sort().join('|') || '*'
  }
  return new RegExp(value)
}

type SettingsTransport = { projectDir: string; onDiagnostic: NonNullable<LoadHooksSettingsOptions['onDiagnostic']> }
type BuiltRegistration = { registration: HookRegistration; identity: string }

function registrationOptions(value: Record<string, unknown>, matcher: string | RegExp) {
  const { timeout, async: asynchronous = false, onFailure: failure = 'ignore' } = value
  if (typeof asynchronous !== 'boolean') throw new HookHandlerError('async must be a boolean')
  if (failure !== 'ignore' && failure !== 'continue' && failure !== 'block') {
    throw new HookHandlerError('onFailure must be continue, ignore, or block')
  }
  const onFailure = failure === 'continue' ? 'ignore' : failure
  return { matcher, timeoutMs: settingsTimeout(timeout), async: asynchronous, onFailure } as const
}

function settingsTimeout(seconds: unknown): number {
  if (seconds === undefined) return timeoutMs()
  if (typeof seconds !== 'number' || !Number.isFinite(seconds) || seconds <= 0) {
    throw new HookHandlerError('timeout must be a positive number of seconds')
  }
  return timeoutMs(Math.ceil(seconds * 1000))
}

interface RegistrationContext {
  common: ReturnType<typeof registrationOptions>
  transport: SettingsTransport & { timeoutMs: number }
  identity: readonly unknown[]
  expand: (text: string) => string
}

function makeRegistration(
  value: unknown, matcher: string | RegExp, options: SettingsTransport,
): BuiltRegistration {
  if (!isObject(value)) throw new HookHandlerError('Hook handler must be an object')
  const common = registrationOptions(value, matcher)
  const context: RegistrationContext = {
    common,
    transport: { ...options, timeoutMs: common.timeoutMs },
    identity: [String(matcher), common.timeoutMs, common.async, common.onFailure],
    expand: text => expandProjectDir(text, options.projectDir),
  }
  if (value.type === 'command' && typeof value.command === 'string' && value.command.trim()) {
    return commandRegistration(value, value.command, context)
  }
  if (value.type === 'http' && typeof value.url === 'string') return httpRegistration(value, value.url, context)
  throw new HookHandlerError('Expected a command hook with command or an HTTP hook with url')
}

function commandRegistration(
  value: Record<string, unknown>, text: string, context: RegistrationContext,
): BuiltRegistration {
  const { common, transport, identity, expand } = context
  if (value.args !== undefined) {
    if (value.shell !== undefined) throw new HookHandlerError('Cannot combine args with shell')
    if (!Array.isArray(value.args) || !value.args.every(arg => typeof arg === 'string')) {
      throw new HookHandlerError('args must be an array of strings and cannot be combined with shell')
    }
    const command = expand(text)
    const args = value.args.map(expand)
    return {
      registration: { ...common, handler: commandHook({ ...transport, command, args }) },
      identity: JSON.stringify([...identity, 'exec', command, args]),
    }
  }
  const shell = value.shell ?? 'bash'
  if (shell !== true && shell !== 'bash' && shell !== 'powershell') throw new HookHandlerError('Invalid command shell')
  const command = shellCommand(text, shell)
  return {
    registration: { ...common, handler: commandHook({ ...transport, shell, command }) },
    identity: JSON.stringify([...identity, 'command', shell, command]),
  }
}

function shellCommand(text: string, shell: true | 'bash' | 'powershell'): string {
  if (shell === 'powershell') return text.replaceAll(projectDirToken, () => '${env:HOOK_PROJECT_DIR}')
  if (shell === true && process.platform === 'win32') return text.replaceAll(projectDirToken, '%HOOK_PROJECT_DIR%')
  return text
}

function httpHeaders(value: unknown): Record<string, string> {
  const headers = new Headers()
  if (value !== undefined) {
    if (!isObject(value)) throw new HookHandlerError('headers must be an object')
    for (const [key, text] of Object.entries(value)) {
      if (typeof text !== 'string') throw new HookHandlerError('Header values must be strings')
      headers.set(key, text)
    }
  }
  headers.delete('content-type')
  return Object.fromEntries(headers.entries())
}

function httpRegistration(
  value: Record<string, unknown>, text: string, context: RegistrationContext,
): BuiltRegistration {
  const { common, transport, identity, expand } = context
  const url = new URL(expand(text))
  if (url.protocol !== 'https:' && url.protocol !== 'http:') {
    throw new HookHandlerError('Hook URL must use HTTP or HTTPS')
  }
  url.hash = ''
  const rawAllowlist = value.allowedEnvVars ?? []
  if (!Array.isArray(rawAllowlist) || !rawAllowlist.every(name => typeof name === 'string')) {
    throw new HookHandlerError('allowedEnvVars must be an array of strings')
  }
  const normalizedHeaders = httpHeaders(value.headers)
  const allowedEnvVars = [...new Set<string>(rawAllowlist)].sort()
  const handler = createHttpHook({ ...transport, url, headers: normalizedHeaders, allowedEnvVars }, true)
  return {
    registration: { ...common, handler },
    identity: JSON.stringify([...identity, 'http', url.href, normalizedHeaders, allowedEnvVars]),
  }
}

function readSettings(file: string): Record<string, unknown> {
  try {
    const settings = parseObject(readFileSync(file, 'utf8'))
    if (!settings) throw new HookHandlerError('Settings must be a JSON object')
    return settings
  } catch (cause) {
    throw new HookHandlerError(`Could not read hook settings from ${file}`, { cause })
  }
}

function eventFor(name: string): HookEventName | undefined {
  return eventAliases.get(name) ?? (eventNames.has(name) ? name as HookEventName : undefined)
}

function registrationsFor(
  groups: unknown, options: Parameters<typeof makeRegistration>[2], report: Report,
): ReturnType<typeof makeRegistration>[] {
  if (!Array.isArray(groups)) {
    report('Expected an array of matcher groups')
    return []
  }
  return groups.flatMap(group => {
    try {
      if (!isObject(group) || !Array.isArray(group.hooks)) {
        throw new HookHandlerError('Expected a matcher group with a hooks array')
      }
      const matcher = matcherFor(group.matcher)
      return group.hooks.flatMap(value => {
        try {
          return [makeRegistration(value, matcher, options)]
        } catch (error) {
          report(error instanceof Error ? error.message : String(error))
          return []
        }
      })
    } catch (error) {
      report(error instanceof Error ? error.message : String(error))
      return []
    }
  })
}

function settingsHooks(
  settings: Record<string, unknown>, file: string, report: LoadHooksSettingsOptions['onDiagnostic'],
): Record<string, unknown> | undefined {
  if (settings.hooks === undefined) return undefined
  if (!isObject(settings.hooks)) {
    report?.({ file, message: 'hooks must be an object' })
    return undefined
  }
  return settings.hooks
}

function settingsEvents(
  hooks: Record<string, unknown>, file: string, diagnostic: LoadHooksSettingsOptions['onDiagnostic'],
): [HookEventName, unknown][] {
  return Object.entries(hooks).flatMap(([name, groups]) => {
    const event = eventFor(name)
    if (event) return [[event, groups]]
    diagnostic?.({ file, event: name, message: 'Unknown hook event' })
    return []
  })
}

export function loadHooksSettings(options: LoadHooksSettingsOptions): HooksConfig {
  const projectDir = resolve(options.projectDir ?? process.cwd())
  const files = options.files.map(path => {
    const file = resolve(projectDir, expandProjectDir(path, projectDir))
    return { file, settings: readSettings(file) }
  })
  if (files.some(({ settings }) => settings.disableAllHooks === true)) return {}

  const config: Partial<Record<HookEventName, HookRegistration[]>> = {}
  const seen = new Set<string>()
  for (const { file, settings } of files) {
    const hooks = settingsHooks(settings, file, options.onDiagnostic)
    if (!hooks) continue
    for (const [event, groups] of settingsEvents(hooks, file, options.onDiagnostic)) {
      const onDiagnostic = (diagnostic: HookDiagnostic): void => {
        options.onDiagnostic?.({ ...diagnostic, event, file })
      }
      const report = (message: string): void => { onDiagnostic({ message }) }
      for (const { registration, identity } of registrationsFor(groups, { projectDir, onDiagnostic }, report)) {
        const key = event + ':' + identity
        if (seen.has(key)) continue
        seen.add(key)
        const registrations = config[event] ??= []
        registrations.push(registration)
      }
    }
  }
  // These handlers dispatch on the input event and are safe to use in each event's slot.
  return config as HooksConfig
}
