import type { JsonObject } from '../../primitives/index.ts'
import { deepFreeze } from '../../primitives/index.ts'
import type { CorrelationContext, ObservationEvent } from '../../observation/index.ts'
import type { LogLevel } from '../../logging/types.ts'
import type { SdkLogger } from '../../logging/types.ts'
import { redactInlineSecrets, sanitizeObservationData } from '../../observation/privacy.ts'
import {
  bindRuntimeLoggerPlatform,
} from '../../platform/logger-platform.ts'
import { cloneJsonObject } from '../common/json-data.ts'
import { boundedText, objectValue, ownData } from '../common/data.ts'
import { RUNTIME_LOG_LIMITS } from './config.ts'
import { validateIntegrationEvidence } from './integration.ts'

import type { RuntimeLoggerContext, RuntimeLoggerTarget } from './logger.ts'
import { compositionPolicy } from '../../internal/rust-host/composition.ts'

export function openLogger(target: RuntimeLoggerTarget, context: RuntimeLoggerContext = {}): SdkLogger {
  return createLogger(target, context)
}

/** Internal run binding; public RuntimeLoggerContext deliberately cannot provide correlation IDs. */
export function correlated(
  target: RuntimeLoggerTarget,
  correlation: CorrelationContext,
  context: RuntimeLoggerContext = {},
): SdkLogger {
  return createLogger(target, context, deepFreeze({ ...correlation }))
}

function createLogger(
  target: RuntimeLoggerTarget, context: RuntimeLoggerContext,
  fixedCorrelation?: CorrelationContext,
): SdkLogger {
  const source = objectValue(context)
  const keys = Reflect.ownKeys(source)
  if (keys.length) compositionPolicy('runtimeLoggerContext', keys.map(key => typeof key === 'string' ? key : null))
  const rawScope = ownData(source, 'scope', false), rawFields = ownData(source, 'fields', false)
  const scope = rawScope === undefined ? undefined : boundedText(rawScope, RUNTIME_LOG_LIMITS.scopeBytes)
  const fields = rawFields == null ? Object.freeze({}) : safeFields(rawFields as Readonly<JsonObject>, target)
  const origin = target.platform.monotonicNow()
  let sequence = 1
  const correlation = fixedCorrelation ?? deepFreeze<CorrelationContext>({
    traceId: target.platform.randomHex(16) as CorrelationContext['traceId'],
    spanId: target.platform.randomHex(8) as CorrelationContext['spanId'],
    parentSpanId: null,
    runId: target.platform.randomHex(16),
  })
  const nextSequence = (): number => {
    if (!Number.isSafeInteger(sequence)) throw new RangeError('Runtime logger sequence exhausted')
    return sequence++
  }
  return bind({ target, correlation, origin, nextSequence, scope, bound: fields })
}

interface RuntimeBoundLoggerInput {
  readonly target: RuntimeLoggerTarget
  readonly correlation: CorrelationContext
  readonly origin: number
  readonly nextSequence: () => number
  readonly scope: string | undefined
  readonly bound: Readonly<JsonObject>
}

function bind(input: RuntimeBoundLoggerInput): SdkLogger {
  const { target, bound } = input
  const receiver = {} as SdkLogger
  const methods: SdkLogger = {
    trace: (message, fields) => write(input, 'trace', message, fields),
    debug: (message, fields) => write(input, 'debug', message, fields),
    info: (message, fields) => write(input, 'info', message, fields),
    warn: (message, fields) => write(input, 'warn', message, fields),
    error: (message, fields) => write(input, 'error', message, fields),
    fatal: (message, fields) => write(input, 'fatal', message, fields),
    child(fields) {
      if (target.isClosed()) return receiver
      return bind({ ...input, bound: safeFields({ ...bound, ...cloneJsonObject(fields) }, target) })
    },
  }
  for (const [name, value] of Object.entries(methods)) {
    Object.defineProperty(receiver, name, { value, configurable: true, writable: true })
  }
  bindRuntimeLoggerPlatform(receiver, target.platform)
  return receiver
}

function write(input: RuntimeBoundLoggerInput, level: LogLevel, message: string, fields: Readonly<JsonObject> = {}) {
  const { target, bound, scope, nextSequence, correlation, origin } = input
  if (target.isClosed()) return
  compositionPolicy('runtimeLogMessage', typeof message === 'string' ? message.length : null)
  const merged = safeFields({ ...bound, ...cloneJsonObject(fields) }, target)
  let integration = false
  try { integration = validateIntegrationEvidence(merged) }
  catch (error) { target.integration('rejected'); throw error }
  const priority = compositionPolicy<ObservationEvent['priority'] | null>('runtimeLogDecision',
    [level, target.minimumLevel])
  if (priority === null) {
    if (integration) target.integration('filtered')
    return
  }
  const result = target.capture(deepFreeze({
    schemaVersion: 1, eventId: target.platform.randomHex(16), sequence: nextSequence(), name: 'sdk.log',
    phase: 'point', occurredAt: new Date(target.platform.wallNow()).toISOString(),
    monotonicMs: Math.max(0, target.platform.monotonicNow() - origin), priority,
    resource: target.resource, correlation,
    data: { level, message: redactInlineSecrets(message), ...(scope === undefined ? {} : { scope }), fields: merged },
  }))
  if (integration) target.integration(result.status === 'accepted' ? 'accepted' : 'rejected')
}

function safeFields(
  fields: Readonly<JsonObject>,
  target: Pick<RuntimeLoggerTarget, 'content' | 'redactors' | 'includeErrorStacks'>,
): Readonly<JsonObject> {
  const cloned = cloneJsonObject(fields)
  const wrapped = sanitizeObservationData({ fields: cloned }, target)
  return wrapped.fields as Readonly<JsonObject>
}
