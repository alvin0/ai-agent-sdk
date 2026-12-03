export const AGENT_CONTROL_TOOLS = Object.freeze({
  complete: 'submit_result',
  requestUserInput: 'request_user_input',
} as const)

const reserved = new Set<string>(Object.values(AGENT_CONTROL_TOOLS))
export function isTopLevelControl(name: string): boolean {
  return reserved.has(name) && name !== AGENT_CONTROL_TOOLS.requestUserInput
}

export function isModeControl(name: string): boolean { return reserved.has(name) }
