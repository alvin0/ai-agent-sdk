import { isProxy, readDataFields, materialize, snapshotPlain } from "./plain.ts"
import { sourcePackets } from "./encoded-run-history.ts"
import type { GenerateOptions } from "../../contract/generate-options.ts"
import type { CallConfig } from '../../contract/call-config.ts'
import type { RuntimeDefaults, ResolvedModelInfo as Info } from '../../contract/model-info.ts'
import { requireRustRuntime } from '../rust-runtime/index.ts'

function admit(operation: string, args: readonly unknown[], hooks?: object) {
  const runtime = requireRustRuntime()
  const input = snapshotPlain(args)
  const packet = input && runtime.catalogPacket(operation, input)
  return packet ? materialize(packet, args, hooks) : runtime.coreJsGlue('modelMetadata', [operation, args, hooks])
}

export function captureCatalogModel(args: readonly unknown[]): Info {
  return admit('resolved', args) as Info
}

export function captureModel(provider: string, model: string, info: Info,
  options: { maxBytes: number; defaults?: RuntimeDefaults }, hooks: object) {
  return admit('normalize', [provider, model, info, options], hooks)
}

export function captureCall(config: CallConfig, info: Info, defaults: RuntimeDefaults, hooks: object) {
  return admit('call', [config, info, defaults], hooks)
}

type Request = { model: Info; config: CallConfig; merge: boolean;
  projection: { input: boolean; tools: boolean; replay: boolean } }
const requestKeys = ["provider", "model", "maxTokens", "reasoningEffort", "temperature", "topP", "stop",
  "contextWindow", "inputModalities", "imagePolicy", "documentPolicy"]

const mapMessages = Array.prototype.map

// A detached run packet has already crossed the history boundary. Never inspect
// an application's own list ahead of the adapter or invoke a messages getter.
function replaySlots(options: GenerateOptions) {
  const list = Object.getOwnPropertyDescriptor(options, "messages")?.value as GenerateOptions["messages"]
  if (!sourcePackets.has(list) || !Object.isFrozen(list) || list.map !== mapMessages) return
  return list.map(message => Boolean(message.source && "replayState" in message.source))
}

// Probe data descriptors only. A getter, inherited value or proxy must be
// read in the order requested by the metadata validator.
export function captureDispatch(provider: string, model: string, info: Info, limit: number,
  defaults: RuntimeDefaults, options: GenerateOptions): Request | undefined {
  if (!isProxy || isProxy(options) || Object.getPrototypeOf(options) !== Object.prototype) return
  if (requestKeys.some(key => key in Object.prototype)) return
  const fields = readDataFields(options, requestKeys)
  if (!Array.isArray(fields)) return
  const config: Record<string, unknown> = {}
  for (let i = 0; i < fields.length; i += 2) config[fields[i] as string] = fields[i + 1]
  const input = snapshotPlain([provider, model, info, limit, defaults, config, replaySlots(options)])
  if (!input) return
  const result = requireRustRuntime().modelCallPacket("dispatch", input)
  return result ? JSON.parse(result) as Request : undefined
}
