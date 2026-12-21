import {binary,temp,start,clear,register,student,teacher} from './fixture.mjs'
import {strict as assert} from 'node:assert'
import {join} from 'node:path'
import {createRequire} from 'node:module'
import {createHash} from 'node:crypto'
import {cpus,release,totalmem} from 'node:os'
import {setTimeout as sleep} from 'node:timers/promises'
import {readFileSync,writeFileSync,statSync,mkdirSync,existsSync} from 'node:fs'
import {DatabaseSync} from 'node:sqlite'
const Zip=createRequire(import.meta.url)('jszip')
const quick=process.argv.includes('--quick')
const users=250,rounds=quick?3:360,interval=5000,entry=quick?2500:60000
const root=temp(),dir=join(root,'数据'),reportPath='reports/'+(quick?'burst':'baseline')+'.json'
mkdirSync('reports',{recursive:true})
const hash=b=>createHash('sha256').update(b).digest('hex')
const stats={version:hash(readFileSync(binary)),os:release(),cpu:cpus()[0].model,threads:cpus().length,ram:totalmem(),network:'127.0.0.1',node:process.version,start:new Date(),users,entry,rounds,interval,bytes:10240,counts:{},errors:[],errorCount:0}
const samples={join:[],save:[],heartbeat:[],submit:[],burst:[],reconnect:[]}
function record(){
 for(const [kind,list] of Object.entries(samples)){
  const sorted=[...list].sort((a,b)=>a-b)
  const pct=q=>Math.ceil(sorted[Math.ceil(sorted.length*q)-1]??0)
  stats.counts[kind]={requests:sorted.length,p50:pct(.5),p95:pct(.95),p99:pct(.99),max:pct(1)}
 }
 stats.updated=new Date()
 writeFileSync(reportPath,JSON.stringify(stats,null,2))
}
async function timed(kind,fn){
 for(let attempt=0;attempt<3;attempt++){
  const start=performance.now()
  try{return await fn()}catch(e){
   stats.errorCount++
   if(stats.errors.length<10)stats.errors.push({kind,error:String(e).slice(0,150)})
   if(kind==='join'||attempt===2)throw e
   await sleep(200)
  }finally{samples[kind].push(performance.now()-start)}
 }
}
const wait=t=>sleep(Math.max(0,t-performance.now()))
const service=await start(root,dir,join(root,'备份'))
try{
 const t0=performance.now()
 const clients=await Promise.all(Array.from({length:users},async(_,i)=>{
  await wait(t0+entry*i/users)
  const no='L'+String(i).padStart(4,'0')
  const {headers,attempt}=await timed('join',()=>register(no))
  return {headers,no,id:attempt.id,exam:attempt.exam_id,revision:attempt.revision}
 }))
 stats.joinDuration=performance.now()-t0
 const exam=clients[0].exam
 assert.equal(new Set(clients.map(c=>c.id)).size,users)
 const request=async(c,route,body,kind)=>timed(kind,async()=>{
  const r=await fetch(student+'/api/'+route,{method:route==='answers'?'PATCH':'POST',headers:c.headers,body:JSON.stringify(body),signal:AbortSignal.timeout(10000)})
  if(!r.ok)throw Error(r.status+' '+await r.text())
  return r.json()
 })
 async function save(c,round,kind){
  const value=(c.no+'-'+round+'-'+c.revision+'-').padEnd(10240,String(round%10))
  const body={current_item_id:'Q01',request_id:crypto.randomUUID(),base_revision:c.revision,changes:[{item_id:'Q01',value,flagged:false}]}
  const ack=await request(c,'answers',body,kind)
  assert.equal(ack.revision,c.revision+1)
  c.revision=ack.revision
  c.expected=hash(value)
 }
 stats.phase='writing'
 record()
 const base=performance.now()
 for(let r=0;r<rounds;r++){
  await Promise.all(clients.map(async(c,i)=>{
   await wait(base+interval*(r+i/users))
   await Promise.all([save(c,r,'save'),request(c,'heartbeat',{},'heartbeat')])
  }))
  if((r+1)%12===0||r===rounds-1){
   stats.completed=r+1;stats.backups=(await service.admin('backups')).list.length;record()
   console.log('round',r+1,'save P95',stats.counts.save.p95,'errors',stats.errorCount,'snapshots',stats.backups)
  }
 }
 await wait(base+interval*rounds)
 stats.duration=performance.now()-base
 if(quick){
  await Promise.all([service.admin('backups',{}),...clients.map(c=>save(c,rounds,'burst'))])
  await sleep(5500)
  await Promise.all(clients.map(c=>save(c,rounds+1,'reconnect')))
 }
 stats.phase='submitting';record()
 const final=performance.now()
 await Promise.all(clients.map(async(c,i)=>{
  await wait(final+9800*i/users)
  const ack=await request(c,'submit',{request_id:crypto.randomUUID(),base_revision:c.revision,current_item_id:'Q01',changes:[]},'submit')
  c.receipt=ack.receipt.number
 }))
 stats.submitDuration=performance.now()-final
 await service.admin('exams/'+exam+'/end',{unsubmitted:0})
 const archive=await fetch(teacher+'/admin/api/exams/'+exam+'/archive')
 assert.equal(archive.status,200)
 const zip=await Zip.loadAsync(await archive.arrayBuffer())
 const mismatches=[]
 const manifest=JSON.parse(await zip.file(/\/manifest\.json$/)[0].async('string'))
 const paths=new Map(manifest.receipts.map(r=>[r.id,r.directory]))
 for(const c of clients){
  const key=paths.get(c.id)
  const answer=await zip.file(key+'/Q01/answer.txt')?.async('nodebuffer')
  const blank=await zip.file(key+'/Q02/answer.txt')?.async('nodebuffer')
  const metadata=JSON.parse(await zip.file(key+'/receipt.json').async('string'))
  if(!answer||hash(answer)!==c.expected||blank?.length!==0||metadata.student.student_no!==c.no||metadata.student.number!==c.receipt)mismatches.push(c.id)
 }
 stats.mismatches=mismatches
 stats.distinctReceipts=new Set(clients.map(c=>c.receipt)).size
 const db=new DatabaseSync(join(dir,'exam.db'),{readOnly:true})
 stats.db=db.prepare('SELECT (SELECT count(*) FROM attempts) attempts,(SELECT count(*) FROM receipts) receipts,(SELECT count(*) FROM mutations) mutations,(SELECT count(*) FROM snapshots) snapshots').get()
 db.close()
 stats.files=Object.fromEntries(['exam.db','exam.db-wal','exam.db-shm'].map(f=>[f,existsSync(join(dir,f))?statSync(join(dir,f)).size:0]))
 await sleep(1700)
 const checked=await service.admin('backups')
 stats.snapshots=checked.list.map(b=>({at:b.created,reason:b.reason,counts:b.counts}))
 stats.backupError=checked.health.error
 assert.equal(stats.distinctReceipts,users)
 assert.equal(stats.db.receipts,users)
 assert.deepEqual(mismatches,[])
 stats.phase='complete'
 record()
 stats.errorRate=stats.errorCount/Object.values(samples).reduce((n,l)=>n+l.length,0)
 stats.latencyPassed=stats.counts.save.p95<=1000&&stats.counts.submit.p95<=3000
 console.log(JSON.stringify(stats.counts),stats.phase,stats.latencyPassed)
}finally{
 record()
 await service.stop()
 clear(root)
}
