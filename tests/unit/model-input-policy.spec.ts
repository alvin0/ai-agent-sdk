import { describe, expect, it, vi } from 'vitest'
import {
  ModelAdapter, ModelRegistry, createTextMessage, type GenerateOptions, type StreamChunk,
} from '@alvin0/ai-agent-sdk-core'

describe('ModelRegistry input policy', () => {
  it('checks both modality scans and policy getters before requiring a strict unsupported input', async () => {
    const dispatch = vi.fn(async function* () {
      yield { type: 'finish' as const, reason: { kind: 'stop' as const } }
    })
    const registry = new ModelRegistry()
    registry.registerAdapter(['fake'], new class extends ModelAdapter {
      override providerInfo(provider: string) { return { id: provider, name: 'Fake' } }
      override resolveModel(provider: string, id: string) {
        return Promise.resolve({ provider, id, name: id, inputModalities: ['text' as const] })
      }

      stream() { return dispatch() }
    })
    const input: GenerateOptions = { provider: 'fake', model: 'm', messages: [] }
    const messages: GenerateOptions['messages'] = [{
      ...createTextMessage('inspect'),
      content: [
        { type: 'image', source: { kind: 'url', url: 'https://x.invalid/a.png' } },
        { type: 'document', source: { kind: 'file', fileId: 'file_1' } },
      ],
    }]
    const reads: string[] = []
    Object.defineProperties(input, {
      messages: { get: () => { reads.push('messages'); return messages } },
      imagePolicy: { get: () => { reads.push('image'); return 'strict' } },
      documentPolicy: { get: () => { reads.push('document'); return 'invalid' } },
    })

    const chunks: StreamChunk[] = []
    for await (const chunk of registry.stream(input)) chunks.push(chunk)
    expect(chunks).toMatchObject([{
      type: 'finish',
      reason: { kind: 'error', failure: { code: 'INVALID_DOCUMENT_POLICY', message: 'invalid document policy' } },
    }])
    expect(reads).toEqual(['messages', 'messages', 'image', 'image', 'document', 'document', 'document'])
    expect(dispatch).not.toHaveBeenCalled()
  })
})
