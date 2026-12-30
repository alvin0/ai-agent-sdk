const console = (() => {
  const stringify = JSON.stringify;
  const format = value => {
    if (typeof value === 'string') return value;
    try { const json = JSON.stringify(value); if (json !== undefined) return json; } catch {}
    try { return String(value); } catch { return '[unprintable]'; }
  };
  const log = prefix => (...args) => __log(stringify(prefix + args.map(format).join(' ')));
  return Object.freeze({ log: log(''), info: log(''), warn: log('warn: '), error: log('error: ') });
})();
