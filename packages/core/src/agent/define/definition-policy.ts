import { getRustRuntime } from '../../internal/rust-runtime/index.ts'
import { utf16Units } from '../../primitives/utf16.ts'
import type { AgentDefinitionInput } from './definition.ts'

const ID_PATTERN = /^[a-zA-Z][a-zA-Z0-9_-]*$/
const ownDescriptor = Reflect.getOwnPropertyDescriptor
const regexTest = RegExp.prototype.test
const regexExec = RegExp.prototype.exec
const stringTrim = String.prototype.trim
const isInteger = Number.isInteger
const isSafeInteger = Number.isSafeInteger

const OPTION_FIELDS = ['maxTurns', 'maxTokens', 'contextWindow', 'inputModalities', 'maxToolCalls'] as const
type OptionField = typeof OPTION_FIELDS[number]
const READ = { present: 0, auto: 1, integer: 2, minimum: 3, empty: 4, duplicates: 5 } as const

export const DEFINITION_LIMIT_ERRORS = [
  "agent maxTurns must be a positive safe integer or 'auto'",
  'agent maxTokens must be a positive safe integer',
  'agent contextWindow must be a positive safe integer',
  'agent inputModalities must be non-empty and unique',
  "agent maxToolCalls must be a positive integer or 'auto'",
] as const

function usesOriginalTextMethod(identifier: boolean): boolean {
  if (identifier) {
    return ownDescriptor(RegExp.prototype, 'test')?.value === regexTest
      && ownDescriptor(RegExp.prototype, 'exec')?.value === regexExec
  }
  return ownDescriptor(String.prototype, 'trim')?.value === stringTrim
}

function acceleratedText(value: string, identifier: boolean): boolean | undefined {
  const rust = getRustRuntime()
  if (typeof value !== 'string' || rust === undefined || !usesOriginalTextMethod(identifier)) return undefined
  if (rust.agentDefinitionStringValid !== undefined) return rust.agentDefinitionStringValid(value, identifier)
  return rust.agentDefinitionTextValid?.(utf16Units(value), identifier)
}

export function validDefinitionId(value: string): boolean {
  return acceleratedText(value, true) ?? ID_PATTERN.test(value)
}

export function nonemptyDefinitionText(value: string): boolean {
  return acceleratedText(value, false) ?? (value.trim().length !== 0)
}

export function nonemptyDefinitionInstructions(input: AgentDefinitionInput): boolean {
  const instructions = input.instructions
  return acceleratedText(instructions, false) ?? compatibleInstructions({ instructions })
}

function compatibleInstructions(input: Pick<AgentDefinitionInput, 'instructions'>): boolean {
  return input.instructions.trim().length !== 0
}

function integerOperand(input: AgentDefinitionInput, key: OptionField): number {
  const owner = Number
  const safe = key !== 'maxToolCalls'
  const predicate = safe ? owner.isSafeInteger : owner.isInteger
  const value = input[key]
  if (predicate === (safe ? isSafeInteger : isInteger)) return typeof value === 'number' ? value : NaN
  return Reflect.apply(predicate, owner, [value]) ? 1 : NaN
}

function minimumOperand(input: AgentDefinitionInput, key: OptionField): number {
  const value: unknown = input[key]
  if (typeof value === 'number') return value
  return (value as number) < 1 ? 0 : 1
}

function booleanFact(value: boolean): number { return value ? 1 : 0 }

function readOption(input: AgentDefinitionInput, field: number, operation: number): number {
  const key = OPTION_FIELDS[field]!
  switch (operation) {
    case READ.present: return booleanFact(input[key] !== undefined)
    case READ.auto: return booleanFact(input[key] === 'auto')
    case READ.integer: return integerOperand(input, key)
    case READ.minimum: return minimumOperand(input, key)
    case READ.empty: return booleanFact(input.inputModalities!.length === 0)
    case READ.duplicates: return booleanFact(new Set(input.inputModalities).size !== input.inputModalities!.length)
    default: throw new TypeError('Unknown agent definition option fact')
  }
}

export function validateDefinitionLimits(input: AgentDefinitionInput): boolean {
  const runtime = getRustRuntime()
  const error = runtime?.agentDefinitionError?.((field, operation) => readOption(input, field, operation))
  if (error === undefined) return false
  if (error !== 0) throw new RangeError(DEFINITION_LIMIT_ERRORS[error - 1])
  return true
}
