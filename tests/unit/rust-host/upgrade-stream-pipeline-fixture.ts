export const text = "Aé🦋"
export const letters = [...text]
export const protocols = ["responses", "chat", "anthropic", "gemini"] as const
export type Protocol = typeof protocols[number]

function responses() {
  const item = { type: "message", id: "i", role: "assistant", status: "completed",
    content: [{ type: "output_text", text, annotations: [] }] }
  return [
    { type: "response.output_item.added", output_index: 0, item: { type: "message", id: "i" } },
    ...letters.map(delta => ({ type: "response.output_text.delta", item_id: "i", output_index: 0,
      content_index: 0, delta })),
    { type: "response.output_item.done", output_index: 0, item },
    { type: "response.completed", response: { id: "r", status: "completed", output: [item],
      usage: { input_tokens: 3, output_tokens: 2, total_tokens: 5 } } },
  ]
}

function chat() {
  return [
    ...letters.map(content => ({ choices: [{ index: 0, delta: { content } }] })),
    { choices: [{ index: 0, delta: {}, finish_reason: "stop" }] },
    { choices: [], usage: { prompt_tokens: 3, completion_tokens: 2, total_tokens: 5 } },
    "[DONE]",
  ]
}

function anthropic() {
  return [
    { type: "message_start", message: { id: "i", role: "assistant", usage: { input_tokens: 3, output_tokens: 0 } } },
    { type: "content_block_start", index: 0, content_block: { type: "text", text: "" } },
    ...letters.map(text => ({ type: "content_block_delta", index: 0, delta: { type: "text_delta", text } })),
    { type: "content_block_stop", index: 0 },
    { type: "message_delta", delta: { stop_reason: "end_turn" }, usage: { output_tokens: 2 } },
    { type: "message_stop" },
  ]
}

function gemini() {
  return [
    { event_type: "step.start", index: 0, step: { type: "model_output" } },
    ...letters.map(text => ({ event_type: "step.delta", index: 0, delta: { type: "text", text } })),
    { event_type: "step.stop", index: 0 },
    { event_type: "interaction.completed", interaction: { status: "completed",
      usage: { total_input_tokens: 3, total_output_tokens: 2, total_tokens: 5 } } },
  ]
}

export function frames(protocol: Protocol) {
  const events = { responses, chat, anthropic, gemini }[protocol]()
  return events.map(value => {
    if (typeof value === "string") return "data: [DONE]\r\n\r\n"
    const type = "type" in value ? value.type : undefined
    const name = "event_type" in value ? value.event_type : type
    const header = name === undefined ? "" : `event: ${name}\r\n`
    return `${header}data: ${JSON.stringify(value)}\r\n\r\n`
  })
}
