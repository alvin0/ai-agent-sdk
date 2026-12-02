export const seed = 481203
export function rng(seed: number) {
  return () => ((seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) / 4294967296)
}
const random = rng(seed)
const pick = xs => xs[Math.floor(random() * xs.length)]
const domains = ['tickets','customers','invoices','deployments','incidents','users']
const operations = ['list','get','status','owner','labels','timeline','metrics','links']
const states = {
  tickets:['open','pending','resolved'], customers:['active','trial','suspended'],
  invoices:['paid','due','overdue'], deployments:['healthy','degraded','rolling'],
  incidents:['investigating','mitigated','closed'], users:['active','invited','disabled'],
}
const str = {type:'string'}, num = {type:'integer'}
const enumeration = values => ({type:'string',enum:values})
const array = items => ({type:'array',items})
const object = (properties, required=Object.keys(properties)) => ({type:'object',properties,required,additionalProperties:false})
const id = (domain,i) => domain.slice(0,3)+'-'+String(i+1).padStart(2,'0')
const db = Object.fromEntries(domains.map(d=>[d,Array.from({length:24},(_,i)=>({
  id:id(d,i),region:pick(['us','eu','apac']),label:pick(['priority','standard','review']),
  status:pick(states[d]), owner:id('users',Math.floor(random()*24)), customer:id('customers',Math.floor(random()*24)),
  units:Math.floor(random()*4000)+10, revision:Math.floor(random()*9000)+1000,
}))]))
const summary = object({id:str,region:str})
const outputs = {
  list:object({rows:array(summary),nextOffset:{type:['integer','null']}}), get:summary,
  status:object({id:str,status:str}),owner:object({id:str,owner:str}),labels:object({id:str,labels:array(str)}),
  timeline:object({id:str,revision:num}),metrics:object({id:str,units:num}),links:object({id:str,customer:str})
}
const meanings = {list:'List directory entries in ID order, at most four per page. Continue with nextOffset until null.', get:'Return the directory entry and its region.',status:'Read the current operational status.',owner:'Resolve the assigned user ID.',labels:'Read the applied classification labels.',timeline:'Read the latest audit revision number.',metrics:'Read the metered unit count.',links:'Resolve the linked customer account ID.'}
export const catalog = domains.flatMap(domain=>operations.map(op=>{
  const properties = {
    ...(op==='list'?{offset:{...num,minimum:0,description:'Zero-based continuation offset from the preceding page.'},limit:{...num,minimum:1,maximum:4,description:'Maximum entries in this response, default four.'}}:{id:{...str,description:'Exact directory identifier for the requested record.'}}),
    region:{...enumeration(['us','eu','apac']),description:'Restrict the lookup to a record in this region.'},
    consistency:{...enumeration(['eventual','snapshot']),description:'Choose a read consistency level. Both read the same frozen snapshot.'},
    audit:object({requestId:str,source:enumeration(['console','automation'])},[]),
    locale:{...enumeration(['en','vi']),description:'Preferred language for display text. Machine identifiers are stable.'},
    snapshot:{...str,enum:['current'],description:'Named snapshot to read. Defaults to current.'},
  }
  return {domain,op,name:domain+'_'+op,description:domain[0].toUpperCase()+domain.slice(1)+' service. '+meanings[op],
    parameters:object(properties,op==='list'?[]:['id']),output:outputs[op]}
}))
export function read(name,args) {
  const spec=catalog.find(s=>s.name===name)
  if (!spec) throw Error('Unknown tool')
  const rows=db[spec.domain].filter(r=>!args.region||args.region===r.region)
  if(spec.op==='list'){
    const offset=args.offset??0,limit=args.limit??4
    if(!Number.isInteger(offset)||offset<0||!Number.isInteger(limit)||limit<1||limit>4)throw Error('Invalid page')
    return {rows:rows.slice(offset,offset+limit).map(({id,region})=>({id,region})),nextOffset:offset+limit<rows.length?offset+limit:null}
  }
  const row=rows.find(r=>r.id===args.id)
  if(!row) throw Error('Record not found')
  const {id,region,status,owner,label,revision,units,customer}=row
  return {get:{id,region},status:{id,status},owner:{id,owner},labels:{id,labels:[label]},timeline:{id,revision},metrics:{id,units},links:{id,customer}}[spec.op]
}
function ts(s) {
  if(s.enum)return s.enum.map(x=>JSON.stringify(x)).join('|')
  if(Array.isArray(s.type))return s.type.map(type=>ts({type})).join('|')
  if(s.type==='array')return 'Array<'+ts(s.items)+'>'
  if(s.type==='object')return '{'+Object.entries(s.properties).map(([k,v])=>k+(s.required.includes(k)?'':'?')+':'+ts(v)).join(',')+'}'
  return s.type==='integer'?'number':s.type
}
// Shared structural aliases avoid charging the same type text 48 times.
const aliases=new Map()
const alias=s=>{const t=ts(s);if(!aliases.has(t))aliases.set(t,'T'+aliases.size);return aliases.get(t)}
const signatures=catalog.map(s=>'  /** '+meanings[s.op]+' */ '+s.name+'(args:'+alias(s.parameters)+'):Promise<'+alias(s.output)+'>')
export const declarations=[...Array.from(aliases,([t,a])=>'type '+a+' = '+t), 'declare const tools: {', ...signatures,'}'].join('\n')
const tasks=[]
function task(key,category,prompt,format,steps,projection) {
  const data=[]
  for(const build of steps) data.push(build(data).map(([n,a])=>read(n,a)))
  tasks.push({id:key,category,prompt:prompt+'\nAnswer with only JSON: '+format,expected:projection(data),steps,projection})
}
for(const [index,[domain,op,ref,related,target,field]] of [
  ['tickets','owner','owner','users','status','status'],['invoices','links','customer','customers','metrics','units'],
  ['incidents','owner','owner','users','get','region'],['deployments','links','customer','customers','labels','labels']
].entries()){
  const ids=[id(domain,index),id(domain,index+6),id(domain,index+14)]
  const aggregate=index===1
  const filtered=index===2
  task('M'+(index+1),'multi', aggregate?'For each of '+ids+' resolve its linked customer and sum the customer metered units, counting once per invoice.':
    filtered?'For '+ids+' resolve the assigned users. Return only incident IDs whose assigned user is in '+read('users_get',{id:read('incidents_owner',{id:ids[0]}).owner}).region+' in the order given.':
    'For '+ids+' resolve the '+(ref==='owner'?'assigned user':'linked customer')+' of each and return their '+field+' in the original order.',
    aggregate?'{"total":<number>}':filtered?'{"ids":[...]}':'{"values":[...]}',
    [()=>ids.map(id=>[domain+'_'+op,{id}]),d=>d[0].map(r=>[related+'_'+target,{id:r[ref]}])],
    d=>aggregate?{total:d[1].reduce((n,r)=>n+r.units,0)}:filtered?{ids:ids.filter((_,i)=>d[1][i].region===d[1][0].region)}:{values:d[1].map(r=>r[field])})
}
for(const [domain,op,field] of [['tickets','timeline','revision'],['customers','metrics','units']]){
  const key=id(domain,4)
  task('S-'+domain,'single','Return the '+field+' for '+key+'.','{"'+field+'":<number>}',[()=>[[domain+'_'+op,{id:key}]]],d=>({[field]:d[0][0][field]}))
}
for(const count of [6,8]){
  const ids=Array.from({length:count},(_,i)=>id('deployments',i*2+(count===8?1:0)))
  task('L'+count,'latency','Fetch current operational status for each deployment in this order: '+ids+'.','{"statuses":["...", ...]}',
    [()=>ids.map(id=>['deployments_status',{id}])],d=>({statuses:d[0].map(r=>r.status)}))
}
export {tasks}
export const fixture={seed,catalog,db,declarations,tasks:tasks.map(({id,category,prompt,expected})=>({id,category,prompt,expected}))}
