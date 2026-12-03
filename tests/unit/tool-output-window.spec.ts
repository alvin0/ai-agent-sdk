import { expect, it } from 'vitest'
import { truncateMiddleToTokens } from '@alvin0/ai-agent-sdk-core/agent'

it.each([
  { text: '\ud800🧪\udc00', maxTokens: 0.5, originalTokens: 1, head: '\ud800', tail: '\udc00' },
  { text: '🧪a🧪', maxTokens: 0.5, originalTokens: 2, head: '🧪', tail: '🧪' },
  { text: 'a🧪b', maxTokens: 0.75, originalTokens: 1, head: 'a', tail: '🧪b' },
  { text: 'xy', maxTokens: 0.75, originalTokens: 1, head: 'x', tail: 'xy' },
  { text: 'abc', maxTokens: 0.25000000000000006, originalTokens: 1, head: 'a', tail: '' },
  { text: 'xy', maxTokens: 0.25000000000000006, originalTokens: 1, head: 'x', tail: 'y' },
  { text: 'a🧪b', maxTokens: Number.NaN, originalTokens: 1, head: '', tail: 'a🧪b' },
  { text: 'abc', maxTokens: Number.NEGATIVE_INFINITY, originalTokens: 1, head: 'a', tail: '' },
])('keeps the original JavaScript code-point slices at a $maxTokens token budget', fixture => {
  const removed = String(fixture.originalTokens - fixture.maxTokens)
  expect(truncateMiddleToTokens(fixture.text, fixture.maxTokens)).toEqual({
    originalTokens: fixture.originalTokens,
    text: `${fixture.head}\n\n[... ${removed} estimated tokens omitted from the middle ...]\n\n${fixture.tail}`,
  })
})

it('preserves numeric coercion and errors for JavaScript callers', () => {
  const text = 'abcdefghi'
  expect(truncateMiddleToTokens(text, '2' as unknown as number)).toEqual({
    originalTokens: 3,
    text: 'abcde\n\n[... 1 estimated tokens omitted from the middle ...]\n\nghi',
  })
  expect(truncateMiddleToTokens(text, Number.POSITIVE_INFINITY)).toEqual({ originalTokens: 3, text })
  expect(() => truncateMiddleToTokens(text, 2n as unknown as number)).toThrow(TypeError)
})
