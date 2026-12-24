import { SendMessageResponse, StreamResponse, type AgentCard } from '@a2a-js/sdk'
import { JsonRpcTransportFactory, type Transport } from '@a2a-js/sdk/client'
import { fromJsonRpcErrorResponse } from '@a2a-js/sdk/errors'
import { requireA2ARustRuntime } from '../internal/rust-runtime/index.ts'

type RpcError = Parameters<typeof fromJsonRpcErrorResponse>[0]
const hooks = {
  SendMessageResponse, StreamResponse,
  fromJsonRpcErrorResponse: fromJsonRpcErrorResponse as (
    response: RpcError) => ReturnType<typeof fromJsonRpcErrorResponse>,
  loadCodec: () => import('@a2a-js/sdk'),
  asyncGenerator: async function* () {},
}

/** Preserve the official client contract and select the private v1 send transport. */
export class RustJsonRpcFactory extends JsonRpcTransportFactory {
  constructor(private readonly fetchImpl: typeof fetch | undefined, legacyCompat: boolean) {
    super({ ...(fetchImpl === undefined ? {} : { fetchImpl }), legacyCompat: { enabled: legacyCompat } })
  }

  override async create(url: string, card: AgentCard): Promise<Transport> {
    return requireA2ARustRuntime().a2aLinkJs('rpcTransport', [super.create(url, card), url, this.fetchImpl],
      hooks) as Promise<Transport>
  }
}
