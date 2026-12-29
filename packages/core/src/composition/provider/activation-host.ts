import { bindActivation, installProviders as install, closeRow as close } from './activation-effects.ts'
export { asynchronous, providerClaimError, providerLifecycleError } from './activation-effects.ts'
// BEGIN @generated public types
import type { SdkLogger } from '../../logging/types.ts'
import type { AdapterRegistrationHandle } from '../../plugin/provider-plugin.ts'
// END @generated public types
import {
// BEGIN @generated public types
  type RuntimeComponentCloseReport
// END @generated public types
} from '../common/errors.ts'
// BEGIN @generated public types
import type { ProviderActivationDeadlines, ProviderRegistration, SharedProviderActivation } from './activation.ts'
// END @generated public types

// BEGIN @generated public types
export type CleanupCode = 'CAPABILITY_CLEANUP_FAILED' | 'PROVIDER_CLEANUP_ASYNC_UNSUPPORTED'
  | 'CAPABILITY_CLEANUP_TIMEOUT'
// END @generated public types
export function closeRow(id: string, code?: CleanupCode): RuntimeComponentCloseReport {
  return close(id, code)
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
  return install(providers, options, start)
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
    this.logger = input.logger
    bindActivation(this, input)
  }
}
