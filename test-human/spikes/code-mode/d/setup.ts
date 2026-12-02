import assert from 'node:assert/strict'
import { toolsFor } from '../b/fixture.ts'
import { allow, surface } from '../b/surface.ts'
import { grant, sessionOptions } from '../b/probe.ts'
import { hiddenRoot } from '../c/exposure.ts'
import { invoke } from '../../fixture-runtime.ts'

export const arms = ['OFF','BOTH','CODE-ONLY']
export function project(tools,arm) {
  const exposed = arm === 'CODE-ONLY' ? tools.filter(t => t.name === 'execute_program') : tools
  const names = arm === 'CODE-ONLY' ? ['execute_program'] : [...allow,'read_tool_output',...(arm === 'BOTH' ? ['execute_program'] : [])]
  assert.deepEqual(exposed.map(t => t.name).sort(), names.sort())
  return exposed
}
export function setup(arm) {
  const bodies = [], children = [], denied = [], effects = {count:0}
  const defs = toolsFor([],effects).filter(t => allow.includes(t.name)).map(t => ({
    ...t, execute(args,ctx) { bodies.push(ctx.callId); return t.execute(args,ctx) }
  }))
  const options = sessionOptions()
  const tools = arm === 'OFF' ? defs : [...defs,surface(defs,'ON-TYPED')]
  options.interceptors.unshift({name:'exposure',async before(call,next) {
    if (hiddenRoot(arm,call)) { denied.push(call.callId); return {kind:'deny',reason:'Hidden tool'} }
    if (call.parentCallId) children.push(call.callId)
    return next()
  }})
  return {tools,options:{...options,...arm === 'OFF'?{}:grant},bodies,children,denied,effects}
}
export async function verifyExposure() {
  const state = setup('CODE-ONLY')
  const schemas = project(state.tools,'CODE-ONLY').map(t => t.name)
  const result = await invoke(state.tools,[
    {tool:'get_row',args:{id:'row-3'}},
    {tool:'execute_program',args:{code:'return await tools.get_row({id:"row-3"})'}}
  ],state.options)
  assert.equal(result.status,'success')
  assert.equal(state.denied.length,1)
  assert.equal(state.children.length,1)
  assert.deepEqual(state.bodies,state.children)
  assert.ok(!state.bodies.includes(state.denied[0]))
  return {schemas,granted:allow,denied:state.denied,children:state.children,executed:state.bodies}
}
