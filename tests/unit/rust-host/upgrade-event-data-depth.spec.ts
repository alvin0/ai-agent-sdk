import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { read } from "./provider-depth-fixture"

function depth(n: number) {
  let value: unknown = 1
  for (let i = 0; i < n; i++) value = [value]
  return value
}

const events = {
  chat: [
    { choices: [{ index: 0, delta: { role: "assistant", content: "hi" }, finish_reason: null }] },
    { choices: [{ index: 0, delta: {}, finish_reason: "stop" }] },
  ],
  responses: [
    { type: "response.output_item.added", item: { id: "i", type: "message" } },
    { type: "response.output_text.delta", item_id: "i", delta: "hi" },
    { type: "response.completed", response: {} },
  ],
  anthropic: [
    { type: "message_start", message: {} },
    { type: "content_block_start", index: 0, content_block: { type: "text", text: "" } },
    { type: "content_block_delta", index: 0, delta: { type: "text_delta", text: "hi" } },
    { type: "content_block_stop", index: 0 },
    { type: "message_stop" },
  ],
  gemini: [
    { event_type: "step.start", index: 0, step: { type: "model_output" } },
    { event_type: "step.delta", index: 0, delta: { type: "text", text: "hi" } },
    { event_type: "step.stop", index: 0 },
    { event_type: "interaction.completed", interaction: { status: "completed" } },
  ],
}

async function collect(name: keyof typeof events, rows: object[]) {
  const body = rows.map(row => "data: " + JSON.stringify(row) + "\n\n").join("")
  return read(name,body)
}

function toolEvents(n: number) {
  const args = { tree: depth(n) }
  const text = JSON.stringify(args)
  const fn = { name: "traverse", arguments: text }
  const item = { type: "function_call", id: "entry", name: fn.name, call_id: "ask", arguments: "" }
  const done = { ...item, arguments: text, status: "completed" }
  const call = { type: "function", index: 0, id: "ask", function: fn }
  const open = { type: "tool_use", id: "ask", name: fn.name, input: {} }
  const initial = { type: "function_call", id: "ask", name: fn.name, arguments: args }
  return {
    chat: [
      { choices: [{ index: 0, delta: { role: "assistant", tool_calls: [call] }, finish_reason: null }] },
      { choices: [{ index: 0, delta: {}, finish_reason: "tool_calls" }] },
    ],
    responses: [
      { type: "response.output_item.added", output_index: 0, item },
      { type: "response.function_call_arguments.delta", item_id: item.id, output_index: 0, delta: text },
      { type: "response.output_item.done", output_index: 0, item: done },
      { type: "response.completed", response: { id: "r", status: "completed", output: [done] } },
    ],
    anthropic: [
      { type: "message_start", message: {} },
      { type: "content_block_start", index: 0, content_block: open },
      { type: "content_block_delta", index: 0, delta: { type: "input_json_delta", partial_json: text } },
      { type: "content_block_stop", index: 0 },
      { type: "message_delta", delta: { stop_reason: "tool_use" } },
      { type: "message_stop" },
    ],
    gemini: [
      { event_type: "step.start", index: 0, step: initial },
      { event_type: "step.stop", index: 0 },
      { event_type: "interaction.completed", interaction: { status: "completed" } },
    ],
  }
}

async function spelling(n: number, malformed = "") {
  const nested = JSON.stringify(depth(n))
  const odd = '{"n": 1.0, "2": true, "1": false, "dup": 1, "dup": 2, "s": "\\u0061", "a": ' + nested + '}'
  const args = malformed === "open" ? odd.replace("]", "") : odd + malformed
  const frames = toolEvents(n).gemini.map(row => "data: " + JSON.stringify(row) + "\n\n")
  const body = frames.join("").replace(JSON.stringify({ tree: depth(n) }), args)
  const { trace } = await read("gemini", body)
  const first = trace[0]
  if (first && typeof first === "object" && "arguments" in first && typeof first.arguments === "string") {
    const value = JSON.stringify(JSON.parse(first.arguments))
    return n === 2 ? { text: first.arguments, value } : { value }
  }
  return trace
}


function replayFrames(extra:unknown) {
  const item={type:"web_search_call",id:"w",action:{type:"search",query:"tool"}}
  const image={type:"image_generation_call",id:"p",status:"completed",result:"AQ=="}
  const url="https://fixture.invalid"
  const content={type:"server_tool_use",name:"web_search",id:"a",input:{query:"tool"}}
  const reply={type:"web_search_tool_result",tool_use_id:"a",content:[],extra}
  const native={type:"content_block_start",index:1,content_block:content}
  const annotation={type:"url_citation",url,extra}
  const delta={type:"citations_delta",citation:{type:"web_search_result_location",url,extra}}
  const start={type:"message_start",message:{usage:{input_tokens:5}}}
  const message=[start,...events.anthropic.slice(1,4)]
  const search=(call: typeof item | typeof image)=>[
    ...events.responses.slice(0,2),
    {type:"response.output_item.added",item:call},
    {type:"response.output_item.done",item:{...call,extra}},
    ...events.responses.slice(2),
  ]
  return [
    ["responses",search(item)],
    ["responses",search(image)],
    ["anthropic",[...message,{...native,content_block:{...content,extra}},...events.anthropic.slice(4)]],
    ["anthropic",[...message,native,{...native,index:2,content_block:reply},...events.anthropic.slice(4)]],
    ["anthropic",[...message.slice(0,3),{type:"content_block_delta",index:0,delta},...events.anthropic.slice(3)]],
    ["gemini",[...events.gemini.slice(0,2),
      {event_type:"step.delta",index:0,delta:{type:"text_annotation_delta",annotations:[annotation]}},
      ...events.gemini.slice(2)]],
  ] as const
}

async function replay() {
  const out=[]
  for (const [name,frames] of replayFrames("extra-value")) {
    const body=frames.map(row=>"data: "+JSON.stringify(row)+"\n\n").join("")
    const ok=await read(name,body)
    const bad=await read(name,body.replace('"extra-value"',"["))
    out.push({name,body,ok:ok.trace,bad:bad.trace})
  }
  return out
}


async function sample() {
  const result = []
  for (const n of [2, 124, 125, 126, 127, 128, 200]) {
    const calls = toolEvents(n)
    const extra = depth(n)
    const unknown = {
      chat: [{ choices: [{ delta: { content: "hi", extra }, finish_reason: "stop" }] }],
      gemini: [{ event_type: "step.start", index: 0, step: { type: "model_output", extra } },
        ...events.gemini.slice(1)],
      anthropic: [{ type: "message_start", message: { extra } }, ...events.anthropic.slice(1)],
      responses: [{ type: "response.output_item.added", item: { type: "message", id: "i", extra } },
        ...events.responses.slice(1)],
    }
    for (const name of ["chat", "responses", "gemini", "anthropic"] as const) {
      const extension = (await collect(name, unknown[name])).trace
      const tool = (await collect(name, calls[name])).trace
      result.push({ n, name, extension, tool })
    }
  }
  const odd = [await spelling(2),await spelling(200),await spelling(200,"open"),await spelling(200," after")]
  return { result, odd, replay: await replay() }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("preserves recursive tool arguments and ignores nested extension data", async () => {
  const expected = readFileSync(join(dirname(parity), "event_data_depth.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
})
