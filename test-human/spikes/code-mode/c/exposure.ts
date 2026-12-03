export function project(tools,arm){
  const visible=arm==='CODE-ONLY'?tools.filter(tool=>tool.name==='execute_program'):tools
  const expected={OFF:48,BOTH:49,'CODE-ONLY':1}[arm]
  if(visible.length!==expected)throw Error('Unexpected model tool set: '+visible.length)
  return visible
}
export function hiddenRoot(arm,call){
  return arm==='CODE-ONLY'&&!call.parentCallId&&call.toolName!=='execute_program'
}
