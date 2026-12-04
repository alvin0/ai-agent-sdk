import type { ResolvedModelInfo } from '../contract/model-info.ts'
import { getRustRuntime } from '../internal/rust-runtime/index.ts'

const facts = {
  providerMatches: 0,
  idMatches: 1,
  nameIsString: 2,
  nameIsEmpty: 3,
  hasContext: 4,
  contextWindow: 5,
  currentContextWindow: 6,
  hasDefaultOutput: 7,
  defaultOutput: 8,
  currentDefaultOutput: 9,
  contextMaximum: 10,
  contextDefault: 11,
  standardPriceInputTokens: 12,
  hasContextMaximum: 13,
  contextWindowAboveMaximum: 14,
  contextDefaultAboveMaximum: 15,
  hasMaxOutput: 16,
  maxOutput: 17,
  currentMaxOutput: 18,
  defaultOutputAboveMaximum: 19,
  defaultOutputClosesContext: 20,
  maxOutputClosesContext: 21,
  hasReasoning: 22,
  reasoningIsEmpty: 23,
  reasoningDuplicates: 24,
  reasoningHasInvalidEntry: 25,
  invalidInputModalities: 26,
  invalidOutputModalities: 27,
  invalidNativeTools: 28,
} as const

const issues = [
  null,
  'mismatched identity',
  'a non-positive context window',
  'a non-positive defaultMaxTokens',
  'invalid context policy',
  'contextWindow above maxContextWindow',
  'a non-positive maxOutputTokens',
  'defaultMaxTokens above maxOutputTokens',
  'no input headroom',
  'empty or duplicated reasoning efforts',
  'invalid input modalities',
  'invalid output modalities',
  'invalid native tools',
] as const

type MetadataFacts = {
  readonly provider: string
  readonly model: string
  readonly info: ResolvedModelInfo
  contextPolicy?: readonly (number | undefined)[]
  capabilities?: readonly (readonly string[] | undefined)[]
  reasoningIds?: readonly unknown[]
}

function numeric(value: unknown): number {
  return typeof value === 'number' ? value : NaN
}

function comparableCapacity(value: unknown): number {
  // The following property read can produce an untyped value or coerce an object.
  if (typeof value === 'number') return value
  return (value as number) <= 0 ? 0 : 1
}

function contextPolicyValue(state: MetadataFacts, index: number): number {
  const { info } = state
  const values = state.contextPolicy ??= [
    info.context?.maxContextWindow, info.context?.defaultContextWindow, info.context?.standardPriceInputTokens,
  ]
  const value = values[index]
  if (value === undefined) return -Infinity
  return value === -Infinity ? NaN : numeric(value)
}

function invalidCapability(state: MetadataFacts, index: number): boolean {
  const { info } = state
  const lists = state.capabilities ??= [info.inputModalities, info.outputModalities, info.nativeTools]
  const values = lists[index]
  return values !== undefined
    && (new Set(values).size !== values.length
      || values.some(value => typeof value !== 'string' || value.length === 0))
}

function reasoningIsEmpty(state: MetadataFacts): boolean {
  const { info } = state
  const ids = info.reasoning!.efforts.map(effort => effort.id)
  state.reasoningIds = ids
  return ids.length === 0
}

function invalidReasoningEntry({ info }: MetadataFacts): boolean {
  return info.reasoning!.efforts.some(effort =>
    typeof effort.id !== 'string' || effort.id.length === 0
    || typeof effort.name !== 'string' || effort.name.length === 0)
}

const readers: Readonly<Record<number, (state: MetadataFacts) => number | boolean>> = {
  [facts.providerMatches]: ({ info, provider }) => info.provider === provider,
  [facts.idMatches]: ({ info, model }) => info.id === model,
  [facts.nameIsString]: ({ info }) => typeof info.name === 'string',
  [facts.nameIsEmpty]: ({ info }) => info.name.length === 0,
  [facts.hasContext]: ({ info }) => info.context !== undefined,
  [facts.contextWindow]: ({ info }) => numeric(info.context!.contextWindow),
  [facts.currentContextWindow]: ({ info }) => comparableCapacity(info.context!.contextWindow),
  [facts.hasDefaultOutput]: ({ info }) => info.defaultMaxTokens !== undefined,
  [facts.defaultOutput]: ({ info }) => numeric(info.defaultMaxTokens),
  [facts.currentDefaultOutput]: ({ info }) => comparableCapacity(info.defaultMaxTokens!),
  [facts.contextMaximum]: state => contextPolicyValue(state, 0),
  [facts.contextDefault]: state => contextPolicyValue(state, 1),
  [facts.standardPriceInputTokens]: state => contextPolicyValue(state, 2),
  [facts.hasContextMaximum]: ({ info }) => info.context?.maxContextWindow !== undefined,
  [facts.contextWindowAboveMaximum]: ({ info }) => info.context!.contextWindow > info.context!.maxContextWindow!,
  [facts.contextDefaultAboveMaximum]: ({ info }) => (info.context!.defaultContextWindow ?? 0)
    > info.context!.maxContextWindow!,
  [facts.hasMaxOutput]: ({ info }) => info.maxOutputTokens !== undefined,
  [facts.maxOutput]: ({ info }) => numeric(info.maxOutputTokens),
  [facts.currentMaxOutput]: ({ info }) => comparableCapacity(info.maxOutputTokens!),
  [facts.defaultOutputAboveMaximum]: ({ info }) => info.defaultMaxTokens! > info.maxOutputTokens!,
  [facts.defaultOutputClosesContext]: ({ info }) => info.defaultMaxTokens! >= info.context!.contextWindow,
  [facts.maxOutputClosesContext]: ({ info }) =>
    info.maxOutputTokens! >= (info.context!.maxContextWindow ?? info.context!.contextWindow),
  [facts.hasReasoning]: ({ info }) => info.reasoning !== undefined,
  [facts.reasoningIsEmpty]: reasoningIsEmpty,
  [facts.reasoningDuplicates]: ({ reasoningIds: ids }) => new Set(ids).size !== ids!.length,
  [facts.reasoningHasInvalidEntry]: invalidReasoningEntry,
  [facts.invalidInputModalities]: state => invalidCapability(state, 0),
  [facts.invalidOutputModalities]: state => invalidCapability(state, 1),
  [facts.invalidNativeTools]: state => invalidCapability(state, 2),
}

function readMetadataFact(state: MetadataFacts, fact: number): number {
  const read = readers[fact]
  if (read === undefined) throw new RangeError('unknown model metadata fact')
  const value = read(state)
  if (typeof value === 'number') return value
  return value ? 1 : 0
}

const safeIntegerCheck = Number.isSafeInteger

export function rustModelMetadataIssue(
  provider: string, model: string, info: ResolvedModelInfo,
): string | null | undefined {
  const runtime = getRustRuntime()
  if (runtime?.modelMetadataPlan === undefined
    || Object.getOwnPropertyDescriptor(Number, 'isSafeInteger')?.value !== safeIntegerCheck) return undefined
  const state: MetadataFacts = { provider, model, info }
  const issue = issues[runtime.modelMetadataPlan(fact => readMetadataFact(state, fact))]
  if (issue === undefined) throw new RangeError('invalid model metadata plan')
  return issue
}
