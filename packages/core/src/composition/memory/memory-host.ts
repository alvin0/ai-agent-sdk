import { AgentSdkError } from '../../errors/agent-sdk-error.ts'
import { requireRustRuntime } from '../../internal/rust-runtime/index.ts'
import { compositionPolicy } from '../../internal/rust-host/composition.ts'
import { runRustPolicy } from '../../internal/rust-host/policy.ts'
import { identityValue } from '../common/identity.ts'
import type { CapturedMemoryBinding } from './types.ts'

const encoder = new TextEncoder()

function identity(value: string) {
  return typeof value === 'string' ? [value, encoder.encode(value).length] : null
}

export function keyFor(binding: CapturedMemoryBinding, agent: string, conversation: string) {
  const key = runRustPolicy(requireRustRuntime().memoryConfigPolicy, 'key', null, kind => {
    switch (kind) {
      case 'scopeKind': return binding.scope.kind
      case 'fixedKey': return Reflect.get(binding.scope, 'key') as unknown
      case 'namespace': return Reflect.get(binding.scope, 'namespace') as unknown
      case 'agent': return identity(agent)
      case 'conversation': return identity(conversation)
      default: throw new Error('Unknown memory key effect')
    }
  })
  return typeof key === 'string' ? key : JSON.stringify(key)
}

export function resumeBinding(snapshot: object, binding?: CapturedMemoryBinding) {
  const field = Object.getOwnPropertyDescriptor(snapshot, 'memoryBindingId')
  const accessor = field !== undefined && !('value' in field)
  const id = field?.value === undefined ? undefined : identityValue(field.value)
  compositionPolicy('memoryResume', { accessor, id, binding: binding?.bindingId }, undefined,
    fault => new AgentSdkError(fault.message, fault.code!))
}
