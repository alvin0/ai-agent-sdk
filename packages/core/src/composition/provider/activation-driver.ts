import { bindPlan } from '../../runtime/registry-plan.ts'
import type { ModelProviderPlugin } from '../../plugin/provider-plugin.ts'
import type { ModelRegistry } from '../../runtime/registry.ts'
import type { SdkLogger } from '../../logging/types.ts'
import { compositionPolicy } from '../../internal/rust-host/composition.ts'
import type { CapturedEmbeddingProvider } from '../embedding/preflight.ts'
import type { EmbeddingRegistry } from '../embedding/registry.ts'
import type { RuntimeEmbeddingProviderRegistrar, RuntimeProviderActivationInput } from '../embedding/activation.ts'
import type { CapturedProvider } from './types.ts'
import type { ProviderRegistration, RuntimeProviderRegistrar } from './activation.ts'
import { installProviders, ProviderActivationHost, type ProviderActivationOptions } from './activation-host.ts'

export function generation(registry: ModelRegistry, providers: readonly CapturedProvider[], logger: SdkLogger,
  options: ProviderActivationOptions) {
  return installProviders(providers, options, (provider, installed, index) => {
    const host = new ProviderActivationHost({ logger, provider, installed, index, options, embedding: false })
    const { id, displayName, family } = provider
    host.install(() => registry.install(bindPlan<ModelProviderPlugin>(provider, { id, displayName, family,
      setup(upstream) {
        const registrar: RuntimeProviderRegistrar = {
          logger,
          registerAdapter: (routes, adapter) =>
            host.registerRoutes(routes, captured => upstream.registerAdapter(captured, adapter)),
          use: middleware => host.use(() => upstream.use(middleware)),
        }
        host.setup(() => provider.setup(Object.freeze(registrar)))
        return () => host.closeGeneration()
      } })))
  })
}

export function embedding(registry: EmbeddingRegistry, providers: readonly CapturedEmbeddingProvider[],
  logger: SdkLogger, options: ProviderActivationOptions) {
  return installProviders(providers, options, (provider, installed, index) => {
    const host = new ProviderActivationHost({ logger, provider, installed, index, options, embedding: true })
    host.install(() => {
      const registrar: RuntimeEmbeddingProviderRegistrar = {
        logger,
        registerEmbeddingAdapter: (routes, adapter, models) =>
          host.registerRoutes(routes, captured => registry.registerEmbeddingAdapter(captured, adapter, models)),
      }
      host.setup(() => provider.setup(Object.freeze(registrar)))
      return undefined
    })
  })
}

export function runtime(input: RuntimeProviderActivationInput) {
  const installed: ProviderRegistration[] = []
  const options = { signal: input.signal, deadlines: input.deadlines, shared: { installed } }
  compositionPolicy('embeddingActivateProviders', null, kind => {
    if (kind === 'generation') generation(input.registry, input.providers, input.logger, options)
    else embedding(input.embeddingRegistry, input.embeddingProviders, input.logger, options)
    return null
  })
  return Object.freeze([...installed])
}
