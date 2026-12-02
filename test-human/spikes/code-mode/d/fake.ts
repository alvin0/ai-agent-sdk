import { ModelAdapter, ToolCallId } from '@alvin0/ai-agent-sdk-core'
import { defineModelProviderPlugin } from '@alvin0/ai-agent-sdk-core/provider'
import { randomUUID } from 'node:crypto'
import { project } from './setup.ts'

// Exercise two SDK rounds, including cached and cache-write counters, through the live recorder.
export function fakeProvider(active) {
  class Fake extends ModelAdapter {
    async resolveModel(provider,id) { return {provider,id,name:id,context:{contextWindow:200000}} }
    async *stream(request) {
      const state = active()
      state.schemas.push(project(request.tools,state.arm).length)
      const first = state.schemas.length === 1
      if (first) {
        const direct = state.arm === 'OFF'
        yield {type:'block-end',index:0,block:{type:'tool-call',id:ToolCallId(randomUUID()),name:direct?'get_row':'execute_program',arguments:JSON.stringify(direct?{id:'row-3'}:{code:'return await tools.get_row({id:"row-3"})'})}}
      } else {
        if (!JSON.stringify(request.messages).includes('94')) throw Error('row value missing from history')
        yield {type:'block-end',index:0,block:{type:'text',text:'{"id":"row-3","amount":94}'}}
      }
      yield {type:'usage',usage:{inputTokens:100,cacheReadTokens:50,cacheWriteTokens:5,outputTokens:10,totalTokens:165}}
      yield {type:'finish',reason:{kind:first?'tool-calls':'stop'}}
    }
  }
  return defineModelProviderPlugin({id:'fixture',routes:['fixture'],displayName:'Worker D scripted',setup(r){r.registerAdapter(new Fake())}})
}
