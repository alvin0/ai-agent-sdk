import { getRustRuntime } from '../internal/rust-runtime/index.ts'

export const MAX_KEY_LENGTH = 128
export const SECRET_KEY = 1
export const CONTENT_KEY = 2
export const SAFE_HEADER = 4

const CONTENT_KEYS = new Set([
  'answer', 'arguments', 'body', 'completion', 'content', 'document', 'filecontent', 'filedata', 'image',
  'input', 'messages', 'output', 'prompt', 'reasoning', 'requestbody', 'responsebody',
  'result', 'text', 'toolarguments', 'toolresult',
])
const SAFE_HEADER_NAMES = new Set(['accept', 'content-type', 'request-id', 'traceparent', 'user-agent'])

export function normalizedKey(key: string): string {
  return key.toLowerCase().replace(/[^a-z0-9]/g, '')
}

export function observationKeyFlags(key: string): number {
  if (key.length > MAX_KEY_LENGTH) return compatibilityFlags(key)
  return getRustRuntime()?.observationKeyFlags?.(key) ?? compatibilityFlags(key)
}

export function isSecretKey(key: string): boolean {
  return (observationKeyFlags(normalizedKey(key)) & SECRET_KEY) !== 0
}

function compatibilityFlags(key: string): number {
  const secret = ['authorization', 'proxyauthorization', 'cookie', 'setcookie'].includes(key)
    || ['apikey', 'accesstoken', 'refreshtoken', 'idtoken', 'clientsecret', 'password', 'sessionsecret']
      .some(part => key.includes(part))
  return (secret ? SECRET_KEY : 0) | (CONTENT_KEYS.has(key) ? CONTENT_KEY : 0)
    | (SAFE_HEADER_NAMES.has(key) ? SAFE_HEADER : 0)
}
