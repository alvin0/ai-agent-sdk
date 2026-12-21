import type { CallConfig } from '../../contract/call-config.ts'
import type { RuntimeDefaults, ResolvedModelInfo as Info } from '../../contract/model-info.ts'
import { requireRustRuntime } from '../rust-runtime/index.ts'
import { materialize, snapshotPlain } from './plain.ts'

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
