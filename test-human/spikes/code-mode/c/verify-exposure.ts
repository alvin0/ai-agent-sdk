import assert from 'node:assert/strict'
import {writeFileSync} from 'node:fs'
import {basename,dirname,resolve} from 'node:path'
import {defineTool} from '@alvin0/ai-agent-sdk-core/agent'
import {invoke} from '../../fixture-runtime.ts'
import {createProgramTool,RESEARCH_QUICKJS_ENTRY} from '../../../../samples/programmatic-tools/program-tool.ts'
import {catalog,read} from './fixture.ts'
import {hiddenRoot,project} from './exposure.ts'

const dir=resolve(process.argv[2]??'')
assert.equal(dirname(dir),resolve('artifacts/spikes'))
assert.match(basename(dir),/^code-mode-c-[\dTZ-]+$/)
const bodies=[],denied=[],children=[]
const tools=catalog.map(s=>defineTool({name:s.name,description:s.description,parameters:s.parameters,
  experimentalOutputSchema:s.output,execute(args,context){bodies.push(context.callId);return read(s.name,args)}}))
tools.push(createProgramTool({executor:'async',quickjsEntry:RESEARCH_QUICKJS_ENTRY}))
assert.deepEqual(project(tools,'CODE-ONLY').map(t=>t.name),['execute_program'])
const args={id:'tic-01'}
const run=await invoke(tools,[{tool:'tickets_status',args},{tool:'execute_program',args:{code:'return await callTool("tickets_status",{id:"tic-01"})'}}],
  {experimentalPrograms:[{tool:'execute_program',allow:catalog.map(s=>s.name),maxCalls:48}],
    interceptors:[{name:'exposure',async before(call,next){
      if(hiddenRoot('CODE-ONLY',call)){denied.push(call.callId);return {kind:'deny',reason:'Hidden tool'}}
      if(call.parentCallId)children.push(call.callId)
      return next()
    }}]})
assert.equal(run.status,'success')
assert.equal(denied.length,1)
assert.equal(children.length,1)
assert.deepEqual(bodies,children)
assert.ok(!bodies.includes(denied[0]))
const pages={}
for(const spec of catalog.filter(s=>s.op==='list')){
  let offset=0,seen=[]
  do{
    const page=read(spec.name,{offset})
    seen.push(...page.rows.map(r=>r.id))
    offset=page.nextOffset
  }while(offset!==null)
  assert.equal(seen.length,24)
  assert.equal(new Set(seen).size,24)
  pages[spec.name]=seen.length
}
const evidence={provider:'scripted',projectedSchemaCount:1,grantedTools:catalog.length,forgedRootsDenied:denied.length,
  admittedChildren:children.length,executedBodies:bodies.length,hiddenRootExecutions:0,enumeratedUniqueRecords:pages}
writeFileSync(dir+'/visibility.json',JSON.stringify(evidence,null,2)+'\n')
console.log(evidence)
