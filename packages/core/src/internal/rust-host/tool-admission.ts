import { bindToolMethod, captured } from '../../agent/tool/callback-binding.ts'
import type { ToolDefinition } from '../../agent/tool/definition.ts'
import { isGeneratedControl, markControl } from '../../agent/tool/generated-control.ts'
import { markCapturedOutputSchema } from '../../agent/tool/output-schema-tree.ts'
import { captureSchema, snapshotToolSchema } from '../../agent/tool/schema-snapshot.ts'
import { definitionHeader, definitionFailure, admitScalars, invalid } from './tool-definition-checks.ts'

// Descriptor tags follow tool::definition::schema_facts. Methods can be
// inherited. Scalar descriptors are captured without invoking accessors.
function captureBehavior(source: object) {
  const facts = new Uint32Array(12)
  let cursor = 0
  function record(fact: number) {
    const word = 9 + (cursor >> 2)
    facts[word] = facts[word]! | (fact << (8 * (cursor & 3)))
    cursor++
  }
  function callback(name: string) {
    const method: unknown = Reflect.get(source, name)
    record(method === undefined ? 1 : typeof method === 'function' ? 2 : 5)
    return typeof method === 'function' ? bindToolMethod(method as (...args: never[]) => unknown, source) : undefined
  }
  function scalar(name: string) {
    const descriptor = Object.getOwnPropertyDescriptor(source, name)
    const value: unknown = descriptor?.value
    record(!descriptor ? 0 : !('value' in descriptor) ? 6 : value === undefined ? 1
      : value === true ? 3 : typeof value === 'number' ? 4 : 5)
    return value
  }
  // Read in wire order, then preserve the public definition's key order.
  const execute = callback('execute')
  const parse = callback('parse')
  const render = callback('render')
  const meta = callback('meta')
  const isConcurrencySafe = callback('isConcurrencySafe')
  const experimentalProgramContext = callback('experimentalProgramContext')
  const timeoutMs = scalar('timeoutMs')
  const maxOutputTokens = scalar('maxOutputTokens')
  const budgetExempt = scalar('budgetExempt')
  const awaitsPerson = scalar('awaitsPerson')
  const completionExempt = scalar('completionExempt')
  const omitResultValue = scalar('omitResultValue')
  const fields = { parse, execute, render, meta, timeoutMs, isConcurrencySafe, experimentalProgramContext,
    omitResultValue, budgetExempt, awaitsPerson, completionExempt, maxOutputTokens, experimentalOutputSchema: undefined as unknown }
  return { facts, fields }
}

export function admitTool<A>(source: ToolDefinition<A>): ToolDefinition<A> {
  try {
    const header = definitionHeader(source)
    if (header.kind === 'reuse') return source
    const { name, description, parameters: input, outputSchema } = header
    const { facts, fields: values } = captureBehavior(source)
    const { snapshot: parameters, verdict } = captureSchema(input, undefined, {
      facts, invalid, output: outputSchema !== undefined, control: isGeneratedControl(source),
    })
    let output
    if (verdict.snapshotOutput) {
      output = snapshotToolSchema(outputSchema)
      markCapturedOutputSchema(output)
    }
    values.timeoutMs = admitScalars(name, description, values)
    values.experimentalOutputSchema = output
    const result: Record<string, unknown> = { name, description, parameters }
    for (const key of Object.keys(values) as (keyof typeof values)[]) {
      if (values[key] !== undefined) result[key] = values[key]
    }
    const tool = Object.freeze(result) as unknown as ToolDefinition<A>
    captured.add(tool)
    return verdict.markControl ? markControl(tool) : tool
  } catch (cause) {
    throw definitionFailure(cause)
  }
}
