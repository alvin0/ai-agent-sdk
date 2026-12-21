import { expect, it } from 'vitest'
import { OPERATION_KINDS } from '../../packages/core/src/agent/accounting/config.ts'
import { UNCHANGED_ANSWER_MARKER } from '../../packages/core/src/agent/loop/control-text.ts'
import {
  AGENT_CONTROL_TOOLS, isModeControl, isTopLevelControl,
} from '../../packages/core/src/agent/mode/control-tools.ts'
import fixture from '../fixtures/parity/deep-mode/control-names.json'
import { TOOL_DEFINITION_LIMITS, TOOL_REGISTRY_ERROR_CODES } from '../../packages/core/src/agent/tool/config.ts'
import toolFixture from '../fixtures/parity/tool/definition-limits.json'

it('preserves the names, order and frozen control and accounting constants', () => {
  expect(AGENT_CONTROL_TOOLS).toEqual(fixture.names)
  expect(Object.keys(AGENT_CONTROL_TOOLS)).toEqual(Object.keys(fixture.names))
  expect(Object.isFrozen(AGENT_CONTROL_TOOLS)).toBe(true)
  expect(UNCHANGED_ANSWER_MARKER).toBe(fixture.marker)
  expect(OPERATION_KINDS).toEqual(fixture.operationKinds)
  expect(Object.isFrozen(OPERATION_KINDS)).toBe(true)
})

it.each(fixture.cases)('classifies $input by exact control name', ({ input, topLevel, mode }) => {
  const name = input as string
  expect(isTopLevelControl(name)).toBe(topLevel)
  expect(isModeControl(name)).toBe(mode)
})

it('preserves the order and values of the frozen tool constants', () => {
  expect(TOOL_DEFINITION_LIMITS).toEqual(toolFixture.limits)
  expect(Object.keys(TOOL_DEFINITION_LIMITS)).toEqual(Object.keys(toolFixture.limits))
  expect(Object.isFrozen(TOOL_DEFINITION_LIMITS)).toBe(true)
  expect(TOOL_REGISTRY_ERROR_CODES).toEqual(toolFixture.codes)
  expect(Object.keys(TOOL_REGISTRY_ERROR_CODES)).toEqual(Object.keys(toolFixture.codes))
  expect(Object.isFrozen(TOOL_REGISTRY_ERROR_CODES)).toBe(true)
})
