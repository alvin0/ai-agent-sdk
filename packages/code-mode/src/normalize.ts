/**
 * Produce a function body for an executor to evaluate inside its guest. Only
 * the guest's Function constructors parse source or instantiate model code.
 */
export function normalizeCode(source: string, mode: 'async' | 'sync' = 'async'): string {
  const fence = /^\s*```(?:js|ts|javascript)?[ \t]*\r?\n([\s\S]*?)\r?\n```\s*$/iu.exec(source)
  const body = (fence?.[1] ?? source).trim()
  const leadingTrivia = /^(?:\s+|\/\/[^\r\n\u2028\u2029]*|\/\*[\s\S]*?\*\/)+/u
  const arrow = /^async\s*\(\s*\)\s*=>/u.test(body.replace(leadingTrivia, ''))
  const sync = mode === 'sync'
  return `const source = ${JSON.stringify(body)}, arrow = ${String(arrow)}, sync = ${String(sync)};\n` + NORMALIZE
}

const NORMALIZE = String.raw`
  const AsyncBody = (async function(){}).constructor;
  const compile = sync ? Function : AsyncBody;
  function attempt(body, ctor = compile) {
    try { return new ctor(body); } catch { return undefined; }
  }
  // A NUL is invalid in code but permitted inside comments, strings, templates
  // and regexp literals. Ask the parser whether a suspected token is active.
  function inLiteral(index) {
    const probe = source.slice(0, index) + '\x00' + source.slice(index);
    return attempt(probe) || (sync && attempt(probe, AsyncBody));
  }
  let validAsyncBody;
  function isSyncIdentifier(index, token) {
    // Escapes preserve identifier names (including property keys), but cannot spell syntax keywords.
    const escaped = source.slice(0, index) + '\\u0061' + source.slice(index + 1);
    if (!attempt(escaped)) return false;
    if (token === 'async') return true;
    // await(x) can also parse as a sync function call. Preserve the await diagnostic
    // when the source parses it as an operator; a local binding named await is sync-only.
    validAsyncBody ??= Boolean(attempt(source, AsyncBody));
    return !validAsyncBody || Boolean(attempt(escaped, AsyncBody));
  }
  function refuse(code, message) { throw Object.assign(new SyntaxError(message), { code }); }
  for (const match of source.matchAll(/(?<![\w$])(?:import|require|async|await)\b/g)) {
    const before = source.slice(0, match.index).trimEnd();
    if (before.endsWith('.') && !before.endsWith('...') && !inLiteral(before.length - 1)) continue;
    const token = match[0];
    const rest = source.slice(match.index + token.length).replace(/^(?:\s|\/\/[^\n]*|\/\*[\s\S]*?\*\/)+/, '');
    const module = token === 'import' && /^[\w$\"'*{(]/.test(rest) || token === 'require' && rest.startsWith('(');
    if (!module && !(sync && !arrow && (token === 'async' || token === 'await'))) continue;
    if (inLiteral(match.index)) continue;
    if (module) refuse('PROGRAM_MODULES_UNSUPPORTED', 'Modules are unavailable in code mode');
    if (isSyncIdentifier(match.index, token)) continue;
    refuse('PROGRAM_ASYNC_UNSUPPORTED', 'Use synchronous tool calls in sync mode');
  }

  const original = new compile(source);
  // Ignore only trailing empty statements and trivia. Trying the original
  // expression first preserves literal text that resembles a comment.
  const ended = /;(?:(?:\s|;)|\/\/[^\n]*|\/\*[\s\S]*?\*\/)*$/;
  function expression(head, tail, call) {
    const close = call ? '\n)()' : '\n)';
    const wrap = expr => attempt(head + '\nreturn (' + expr + close, call ? Function : compile);
    return wrap(tail) || wrap(tail.replace(ended, ''));
  }
  // Invoke a standalone arrow, then try the longest complete expression
  // suffix, then fall back to the original body. Execute only the winner.
  if (arrow) {
    const invoke = expression('', source, true);
    if (invoke) return invoke();
  }
  const cuts = [0, ...Array.from(source.matchAll(/[;\n}]/g), m => m.index + 1)];
  for (const cut of cuts) {
    const head = source.slice(0, cut), tail = source.slice(cut).trim();
    if (!tail || /^(?:(?:async\s+)?function|class)\b/.test(tail)) continue;
    if (cut && !head.endsWith(';') && !/^(?:\+\+|--)/.test(tail) && /^[+*/.?([\x60-]/.test(tail)) continue;
    const fn = expression(head, tail, false);
    if (fn && (!cut || (attempt(head) && !inLiteral(cut)))) return fn();
  }
  return original();
`
