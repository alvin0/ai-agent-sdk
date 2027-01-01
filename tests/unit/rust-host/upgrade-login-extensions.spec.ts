import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import {
  getCodexTokens, memoryCodexCredentialStore, readJwtClaims, refreshCodexTokens, runDeviceCodeLogin,
} from "@alvin0/ai-agent-sdk-provider-codex"
import {
  exchangeCopilotToken, memoryCopilotCredentialStore, runCopilotDeviceLogin,
} from "@alvin0/ai-agent-sdk-provider-copilot"

const extensions = {
  escaped: '"unused":"\\ud83d"',
  integer: '"unused":18446744073709551617',
  deep: '"unused":' + "[".repeat(200) + "1" + "]".repeat(200),
  duplicate: '"unused":false,"unused":true',
}
const issuer = "https://fixture.invalid"
const clientId = "fixture-client"
const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const fixture = join(dirname(parity), "login_extensions.json")

function body(data: object, extra: string) {
  return JSON.stringify(data).slice(0, -1) + "," + extra + "}"
}

function replies(rows: string[]) {
  let cursor = 0
  return async () => {
    const reply = rows[cursor++]
    if (!reply) throw new Error("unexpected request")
    return new Response(reply, { headers: { "content-type": "application/json" } })
  }
}

function clock() {
  let now = 0
  return {
    now: () => now,
    setTimeout(handler: () => void, ms: number) {
      queueMicrotask(() => { now += ms; handler() })
      return {}
    },
    clearTimeout() {},
  }
}

function claims(extra: string) {
  const account = { chatgpt_account_id: "account", chatgpt_account_is_fedramp: true }
  const payload = body({ "https://api.openai.com/auth": account }, extra)
  return "fixture." + Buffer.from(payload).toString("base64url") + ".offline"
}

async function rotation(extra: string) {
  const tokens = { access_token: "access", id_token: "offline", refresh_token: "grant" }
  const store = memoryCodexCredentialStore({ loginId: "example", tokens })
  const cases = []
  for (const [status, fields] of [
    [200, { access_token: "rotated" }], [400, { error: "refresh_token_reused" }],
    [401, { error: { code: "invalid_grant" } }], [503, { code: "server_error" }], [200, { id_token: 3 }],
  ] as const) {
    const text = body(fields, extra)
    const fetch = async () => new Response(text, { status, headers: { "content-type": "application/json" } })
    const result = await refreshCodexTokens(store, { issuer, clientId, fetch }).then(
      value => value.access_token, (error: { code: string; message: string }) => [error.code, error.message],
    )
    cases.push({ status, text, result })
  }
  return cases
}

async function codex(extra: string) {
  const jwt = claims(extra)
  const rows = [
    body({ device_auth_id: "device", user_code: "ABCD", interval: "1" }, extra),
    body({ authorization_code: "code", code_verifier: "verifier" }, extra),
    body({ access_token: "access", refresh_token: "refresh", id_token: jwt }, extra),
  ]
  const store = memoryCodexCredentialStore()
  await runDeviceCodeLogin(store, { issuer, clientId, fetch: replies(rows) }, { onPrompt() {} })
  const tokens = await getCodexTokens(store, { refreshIfNeeded: false })
  return { rows, claims: readJwtClaims(tokens.id_token), access: tokens.access_token, refresh: await rotation(extra) }
}

async function copilot(extra: string) {
  const rows = [
    body({ device_code: "offline", user_code: "ABC", verification_uri: "https://github.com/login/device",
      interval: 2, expires_in: 90 }, extra),
    body({ access_token: "grant", token_type: "bearer", scope: "read:user", login: "user", id: 14 }, extra),
    body({ token: "offline", expires_at: 4102444800, endpoints: { api: issuer } }, extra),
  ]
  const fetch = replies(rows)
  const login = await runCopilotDeviceLogin(memoryCopilotCredentialStore(), { fetch, timer: clock(), clientId })
  const token = await exchangeCopilotToken({ token: "grant" }, { fetch })
  return { rows, token, scope: login.scope, login: login.login, accountId: login.accountId }
}

async function sample() {
  const cases = []
  for (const [name, extra] of Object.entries(extensions)) {
    cases.push({ name, codex: await codex(extra), copilot: await copilot(extra) })
  }
  return cases
}

it("keeps device grants and account routing when the service adds unrelated fields", async () => {
  expect(await sample()).toEqual(JSON.parse(readFileSync(fixture, "utf8")))
})

it("still validates the fields used to route and expire a token", async () => {
  const invalid = body({ token: "offline", expires_at: false }, extensions.deep)
  await expect(exchangeCopilotToken({ token: "offline" }, { fetch: replies([invalid]) })).rejects.toMatchObject({
    code: "COPILOT_TOKEN_MALFORMED",
    message: "the Copilot token-exchange response carried no readable expires_at; " +
      "this SDK does not invent a token lifetime",
  })
  const payload = body({ "https://api.openai.com/auth": {
    chatgpt_account_id: false, chatgpt_account_is_fedramp: "true",
  } }, extensions.escaped)
  const data = readJwtClaims("fixture." + Buffer.from(payload).toString("base64url") + ".offline")
  expect(data?.isFedramp).toBe(false)
  expect(data?.accountId).toBeUndefined()
})
