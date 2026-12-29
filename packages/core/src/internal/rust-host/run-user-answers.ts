import type { UserInputQuestion } from "../../agent/mode/user-input.ts"
import { toolPolicy } from "../../agent/tool/rust-tool.ts"

function check(form: "answers" | "answer" | "key", present: boolean, texts?: boolean) {
  return toolPolicy<string | null>("broker", { op: "response", form, present, texts })
}

function observedAnswer(value: { answers?: unknown } | undefined) {
  const array = value !== null && typeof value === "object" && Array.isArray(value.answers)
  if (!array) return check("answer", false)
  const answer = value as { answers: unknown[] }
  const present = answer.answers.length > 0
  const texts = present && answer.answers.every(item => typeof item === "string" && item.trim().length > 0)
  return check("answer", present, Boolean(texts))
}

/** Read only the answers the broker asks to validate, in publication order. */
export function responseProblem(questions: readonly UserInputQuestion[], response: unknown) {
  const answers = (response as { answers?: unknown } | null | undefined)?.answers
  const object = answers !== null && typeof answers === "object" && !Array.isArray(answers)
  const problem = check("answers", object)
  if (problem !== null) return problem
  const expected = new Set(questions.map(question => question.id))
  const rows = answers as Record<string, { answers?: unknown }>
  for (const id of expected) {
    const prefix = observedAnswer(rows[id])
    if (prefix !== null) return prefix + id + '"'
  }
  for (const id of Object.keys(rows)) {
    const prefix = check("key", expected.has(id))
    if (prefix !== null) return prefix + id + '"'
  }
  return undefined
}
