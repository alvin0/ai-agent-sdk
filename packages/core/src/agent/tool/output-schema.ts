/** The supported JSON Schema subset is shared with the portable core. */
import type { JsonValue } from '../../primitives/index.ts'
import { requireToolRuntime } from './rust-tool.ts'
import { packSchema, packValue } from './output-schema-tree.ts'

export type OutputSchemaVerdict = 'valid' | 'invalid' | 'unsupported'

const verdicts = ['valid', 'invalid', 'unsupported'] as const

export function checkOutputSchema(schema: JsonValue, value: JsonValue): OutputSchemaVerdict {
  const runtime = requireToolRuntime()
  const encoded = packSchema(schema)
  if (!encoded) return 'unsupported'
  if (encoded.terminal !== undefined) return encoded.terminal
  const data = packValue(value, encoded)
  if (!data) return 'unsupported'
  return verdicts[runtime.validateCapturedOutputSchema(encoded.words, data)] ?? 'unsupported'
}

export function outputSchemaSupported(schema: JsonValue): boolean {
  return packSchema(schema)?.supported === true
}
