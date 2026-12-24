import { AgentSdkError } from '../../errors/agent-sdk-error.ts'
import { requireCompositionRuntime } from '../../internal/rust-host/composition.ts'
// BEGIN @generated public types
import type { SdkLogger } from '../../logging/types.ts'
import type { AdapterRegistrationHandle } from '../../plugin/provider-plugin.ts'
// END @generated public types
import { arrayData } from '../common/data.ts'
import { AgentRuntimeConstructionError, checkPreflightAbort,
// BEGIN @generated public types
  type RuntimeComponentCloseReport
// END @generated public types
} from '../common/errors.ts'
import { beginCoreCapabilityOperation } from '../logging/capability.ts'
// BEGIN @generated public types
import type { ProviderActivationDeadlines, ProviderRegistration, SharedProviderActivation } from './activation.ts'
// END @generated public types

export const providerLifecycleError = () => activate<AgentSdkError>('lifecycleError', [AgentSdkError])
export const providerClaimError = () => activate<AgentSdkError>('claimError', [AgentSdkError])
export function asynchronous(value: unknown): boolean { return activate('asynchronous', [value]) }
// BEGIN @generated public types
export type CleanupCode = 'CAPABILITY_CLEANUP_FAILED' | 'PROVIDER_CLEANUP_ASYNC_UNSUPPORTED'
  | 'CAPABILITY_CLEANUP_TIMEOUT'
// END @generated public types
export function closeRow(id: string, code?: CleanupCode): RuntimeComponentCloseReport {
  return activate('closeRow', [id, code])
}

// BEGIN @generated public types
export interface ProviderActivationOptions {
  readonly signal?: AbortSignal | undefined;
  readonly deadlines?: ProviderActivationDeadlines | undefined;
  readonly shared?: SharedProviderActivation | undefined;
}

interface ActivationProvider {
  readonly id: string;
  readonly routes: readonly string[];
}

interface ActivationInput {
  readonly provider: ActivationProvider;
  readonly logger: SdkLogger;
  readonly options: ProviderActivationOptions;
  readonly installed: ProviderRegistration[];
  readonly index: number;
  readonly embedding: boolean;
}
// END @generated public types
export function installProviders<T extends ActivationProvider>(providers: readonly T[],
  options: ProviderActivationOptions, start: (provider: T, installed: ProviderRegistration[],
    index: number) => void): readonly ProviderRegistration[] {
  return activate('install', [providers, options, start, checkPreflightAbort])
}
// BEGIN @generated public types
export interface ProviderActivationHost {
  install(register: () => (() => void) | undefined): void;
  setup(invoke: () => unknown): void;
  closeGeneration(): void;
  registerRoutes(input: readonly string[],
    register: (routes: readonly string[]) => AdapterRegistrationHandle): AdapterRegistrationHandle;
  use(register: () => () => void): () => void;
}
// END @generated public types
export class ProviderActivationHost {
// BEGIN @generated public types
  declare readonly logger: SdkLogger;
// END @generated public types
  constructor(input: ActivationInput) {
    activate('new', [this, input, { EmbeddingActivation: requireCompositionRuntime().EmbeddingActivation,
      beginCoreCapabilityOperation, checkPreflightAbort, arrayData, AgentSdkError, AgentRuntimeConstructionError }])
  }
}
function activate<T>(operation: string, args: readonly unknown[]): T {
  return requireCompositionRuntime().coreJsGlue('compositionProviderActivation', [operation, args]) as T
}
