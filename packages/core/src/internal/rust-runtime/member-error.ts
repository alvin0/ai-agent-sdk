function callHandler(handler: { call(): never }): never {
  return handler.call()
}

function callRewrite(policy: { rewritesArguments(): never }): never {
  return policy.rewritesArguments()
}

// Rust supplies either a nullish receiver or the already-read non-callable
// method. The only receivers used for calls are fresh local shadows.
export function memberError(value: unknown, key: string, call = false): never {
  if (!call) return (value as Record<string, never>)[key]!
  const method = value as () => never
  if (key === "call") return callHandler({ call: method })
  if (key === "rewritesArguments") return callRewrite({ rewritesArguments: method })
  if (key === "request") { const broker = { request: method }; return broker.request() }
  const receiver = { [key]: method }
  return receiver[key]!()
}
