// Serialized into the QuickJS guest. The constructor below only checks syntax.
// The worker evaluates the chosen body once, with its normal lexical bridge.
export function normalizeCode(source: string): string {
  const fenced = /^\s*```(?:javascript|js)?[ \t]*\r?\n([\s\S]*?)\r?\n```\s*$/i.exec(source)
  const code = (fenced?.[1] ?? source).trim().replace(/;\s*$/, '')
  const AsyncBody = (async () => {}).constructor
  const parses = (body: string) => {
    try { Reflect.construct(AsyncBody, [body]); return true }
    catch { return false }
  }
  if (!parses(code)) throw SyntaxError('invalid async function body')
  if (/^async\s*(?:\([^()]*\)|[a-z_$][\w$]*)\s*=>/i.test(code) && parses('return (' + code + '\n)()'))
    return 'return await (' + code + '\n)()'
  // Prefer the longest complete expression suffix. Bound speculative parsing.
  const cuts = [0, ...Array.from(code.matchAll(/[;\n]/g), m => m.index + 1).slice(-128)]
  for (const cut of cuts) {
    const head = code.slice(0, cut)
    const tail = code.slice(cut).trim()
    if (!tail || !parses(head)) continue
    // A leading operator after a newline may continue the preceding initializer.
    if (cut && head.endsWith('\n') && /^[+*/.?(\[\x60-]/.test(tail)) continue
    const candidate = head + '\nreturn (' + tail + '\n)'
    if (parses(candidate)) return candidate
  }
  return code
}
export function guestProbe(source: string) {
  return '/*native*/const body = (' + normalizeCode.toString() + ')(' + JSON.stringify(source)
    + '); return await eval("(async () => {\\n" + body + "\\n})()")'
}
