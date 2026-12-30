const TOOLS = JSON.parse(__catalog);
const tools = new Proxy(Object.create(null), {
  get: (_, name) => typeof name === 'string' && name !== 'then' ? args => callTool(name, args) : undefined,
});
$async function callToolResult(tool, args, options) {
  const _args = __encodeArguments(args === undefined ? {} : args);
  return JSON.parse($await __callTool(String(tool), _args, !!(options && options.retain)));
}
$async function callTool(name, args) { return ($await callToolResult(name, args)).value; }
$async function loadResult(handle) {
  return JSON.parse($await __loadResult(String(handle))).value;
}
