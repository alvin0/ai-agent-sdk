import { describe, expect, it } from 'vitest'
import {
  defineCredentialSource, defineCredentialStore,
} from '../../../packages/core/src/composition/credential/definition.ts'
import type {
  CredentialSourceDefinition, CredentialStoreDefinition,
} from '../../../packages/core/src/composition/credential/types.ts'
import recording from '../../fixtures/parity/composition/credential-definition.json'

describe('recorded credential definitions', () => {
  it.each(recording)('replays $kind with $fields and throwing method $throws', row => {
    const trace: [string, PropertyKey][] = []
    const methods = row.kind === 'source' ? ['resolve'] : ['read', 'commit']
    const target = {
      ...row.fields,
      ...Object.fromEntries(methods.map(name => [name, () => {
        throw new Error('An author helper must not invoke a method')
      }])),
    }
    const definition = new Proxy(target, {
      getOwnPropertyDescriptor(receiver, key) {
        trace.push(['field', key])
        return Reflect.getOwnPropertyDescriptor(receiver, key)
      },
      get(receiver, key, receiverThis) {
        trace.push(['method', key])
        if (row.throws === key) throw new Error('getter failure')
        return Reflect.get(receiver, key, receiverThis)
      },
    })
    const author = () => row.kind === 'source'
      ? defineCredentialSource(definition as unknown as CredentialSourceDefinition)
      : defineCredentialStore(definition as unknown as CredentialStoreDefinition<unknown>)
    if (row.outcome.code === undefined) {
      const result = author()
      expect({
        kind: result.kind,
        id: result.id,
        ...('label' in result ? { label: result.label } : {}),
        apiVersion: result.apiVersion,
        keys: Object.keys(result),
        frozen: Object.isFrozen(result),
      }).toEqual(row.outcome)
    } else {
      expect(author).toThrow(expect.objectContaining(row.outcome))
    }
    expect(trace).toEqual(row.trace)
  })
})
