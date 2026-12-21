// BEGIN @generated public types
import type { SdkLogger } from '../../logging/types.ts'
// END @generated public types
import { leafPolicy } from './leaf.ts'
import { requireRustRuntime } from '../rust-runtime/index.ts'

// BEGIN @generated public types
type Profile = 'mcp-client' | 'a2a' | 'mcp-server'

interface Terminal {
  success(): void;
  fail(code?: string): void;
  abort(): void;
}

interface Integration extends Terminal {
  attempt(number: number): Terminal;
}
// END @generated public types

const hooks = () => ({ leafPolicy })
const glue = (action: string, params: unknown[]): unknown =>
  requireRustRuntime().coreJsGlue('hostHelpers', [action, params, hooks()])

function begin(profile: Profile, logger: SdkLogger | undefined, family: string, operation: string): Integration {
  return glue('integrationBegin', [profile, logger, family, operation]) as Integration
}
function beginPair(profile: Profile, logger: SdkLogger | undefined, family: string, operation: string): unknown {
  return glue('integrationPair', [profile, logger, family, operation])
}
function errorCode(profile: Profile, error: unknown): string {
  return glue('integrationCode', [profile, error]) as string
}
function child(logger: SdkLogger | undefined, scope: string): SdkLogger | undefined {
  return glue('integrationChild', [logger, scope]) as SdkLogger | undefined
}

export function installIntegrationHost(adapter: object): void {
  Object.defineProperty(adapter, Symbol.for('@alvin0/ai-agent-sdk/companion-integration-host'), {
    value: { begin, beginPair, errorCode, child },
  })
}
