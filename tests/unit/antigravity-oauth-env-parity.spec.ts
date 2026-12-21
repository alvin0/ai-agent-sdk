import { describe, expect, it } from 'vitest'
import { withAntigravityOAuthEnvironment } from '../../packages/auth-node/src/antigravity-oauth.ts'
import fixture from '../fixtures/parity/auth-node/antigravity-oauth-env.json' with { type: 'json' }

describe('Antigravity Node OAuth defaults TypeScript recording', () => {
  it.each(fixture)('keeps the recorded environment and option precedence', ({ options, env, output }) => {
    expect(withAntigravityOAuthEnvironment(options, env)).toEqual(output)
  })
})
