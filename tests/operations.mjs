// Run against the packaged EXE on otherwise unused local ports, using only generated identities.
import {strict as assert} from 'node:assert'
import {join} from 'node:path'
import {once} from 'node:events'
import {spawnSync,spawn} from 'node:child_process'
import {existsSync,readFileSync,writeFileSync,renameSync,appendFileSync} from 'node:fs'
import {DatabaseSync} from 'node:sqlite'
import {createRequire} from 'node:module'
import {setTimeout as wait} from 'node:timers/promises'
import {binary,temp,clear,start,register,student,teacher} from './fixture.mjs'
const {chromium}=createRequire(import.meta.url)('playwright')
const root=temp(),data=join(root,'非还原 数据'),backup=join(root,'独立 快照')
const body=(n,text)=>({base_revision:n,current_item_id:'Q01',request_id:crypto.randomUUID(),
 changes:[{item_id:'Q01',value:text,flagged:true}]})
const save=(headers,b)=>fetch(student+'/api/answers',{method:'PATCH',headers,body:JSON.stringify(b)})
const read=async headers=>{
 const res=await fetch(student+'/api/attempt',{headers})
 assert.equal(res.status,200)
 return res.json()
}
async function eventually(check){
 for(let n=0;n<60;n++){
  const result=await check()
  if(result)return result
  await wait(150)
 }
 assert.fail('操作超时')
}
let service,browser
try{
 // A file at the target directory path simulates unavailable backup storage.
 writeFileSync(backup,'unavailable')
 service=await start(root,data,backup)
 const {admin,exe}=service
 const blocked=spawnSync(exe,[join(root,'端口测试')],{windowsHide:true,encoding:'utf8',timeout:8000})
 assert.notEqual(blocked.status,0)
 assert.match(blocked.stderr,/8080/)
 assert.ok(!existsSync(join(root,'端口测试')))
 const a=await register('00001'),b=await register('00002')
 assert.notEqual(a.attempt.id,b.attempt.id)
 assert.equal((await save(a.headers,body(0,'考试甲：中文\n  保留缩进'))).status,200)
 assert.equal((await save(b.headers,body(0,'考试乙：独立答卷'))).status,200)
 const foreign={...a.headers,'x-session-tag':b.headers['x-session-tag']}
 assert.equal((await save(foreign,body(1,'不得覆盖'))).status,401)
 assert.equal((await fetch(student+'/api/submit',{method:'POST',headers:foreign,body:JSON.stringify(body(1,'不得提交'))})).status,401)
 for(const [owner,hidden] of [[a,b],[b,a]]){
  const state=await read(owner.headers)
  assert.equal(state.attempt.id,owner.attempt.id)
  assert.ok(!JSON.stringify(state).includes(hidden.attempt.name))
  assert.ok(!JSON.stringify(state).includes(hidden.headers.cookie.split('=')[1]))
 }
 for(const path of ['backups','library','exams/1/review','exams/1/archive','exams/1/export','attempts/1/archive']){
  assert.equal((await fetch(student+'/admin/api/'+path,{headers:a.headers})).status,404)
 }
 assert.equal((await fetch(teacher+'/admin/api/backups',{method:'POST'})).status,403)
 assert.equal((await fetch(teacher+'/admin/api/backups',{headers:{Origin:student}})).status,403)
 assert.equal((await fetch(teacher+'/admin/api/attempts/1/grades',{method:'PUT'})).status,403)
 console.log('端口冲突、师生访问隔离、跨会话读写保护与教师写操作校验通过')
 await eventually(async()=>(await admin('backups')).health.error)
 assert.equal((await save(a.headers,body(1,'故障期间已确认'))).status,200)
 browser=await chromium.launch({executablePath:process.env.CHROME_EXE})
 const page=await browser.newPage()
 page.setDefaultTimeout(8000)
 page.on('dialog',d=>d.accept())
 const outside=[]
 await page.route('**/*',r=>{
  const url=new URL(r.request().url())
  if(url.origin===teacher)return r.continue()
  outside.push(url.origin)
  return r.abort()
 })
 await page.goto(teacher)
 await page.getByText(/备份异常/).waitFor()
 await page.getByRole('button',{name:'备份',exact:true}).click()
 renameSync(backup,backup+'.flag')
 await page.getByRole('button',{name:'立即备份'}).click()
 await page.getByText(/备份完成/).waitFor()
 const status=await admin('backups')
 assert.equal(status.health.error,null)
 assert.ok(status.free>0)
 const m=status.list[0]
 assert.deepEqual([m.counts.exams,m.counts.attempts,m.counts.answers],[1,2,2])
 assert.equal((await save(a.headers,body(2,'快照之后的答案'))).status,200)
 await page.getByText('校验并恢复副本').first().click()
 const label=await page.getByText(/校验通过/).innerText()
 const restored=label.split('　').at(-1)
 assert.ok(existsSync(join(restored,'exam.db')))
 assert.deepEqual(outside,[])
 await browser.close()
 browser=null
 const db=new DatabaseSync(join(data,'exam.db'))
 db.exec("CREATE TRIGGER fail_storage BEFORE INSERT ON mutations BEGIN SELECT RAISE(ABORT,'disk full'); END")
 assert.equal((await save(a.headers,body(3,'不能确认'))).status,503)
 assert.ok((await admin('backups')).health.write_error)
 db.exec('DROP TRIGGER fail_storage')
 db.close()
 assert.equal((await read(a.headers)).attempt.revision,3)
 console.log('备份失败告警、继续答题、手动重试、网页恢复、数据库写失败回滚通过')
 const source=join(backup,m.file.slice(0,-3))
 const cli=(path)=>spawnSync(exe,['--restore',source,path],{windowsHide:true,timeout:10000,encoding:'utf8'})
 const copy=join(root,'手工 还原')
 assert.equal(cli(copy).status,0)
 assert.notEqual(cli(copy).status,0)
 assert.notEqual(cli(data).status,0)
 const bad=join(root,'损坏不发布')
 const manifest=join(source,'manifest.json')
 const original=readFileSync(manifest)
 writeFileSync(manifest,JSON.stringify({...m,counts:{...m.counts,answers:99}}))
 assert.notEqual(cli(bad).status,0)
 assert.ok(!existsSync(bad))
 writeFileSync(manifest,original)
 appendFileSync(join(source,m.file),'damage')
 assert.notEqual(cli(bad).status,0)
 assert.ok(!existsSync(bad))
 console.log('命令行恢复、禁止覆盖、篡改计数与损坏摘要拒绝通过')
 await service.stop()
 service=await start(root,data,backup)
 const current=await read(a.headers)
 assert.equal(current.answers[0].value,'快照之后的答案')
 assert.equal(current.attempt.ends_at,a.attempt.ends_at)
 await service.stop()
 service=await start(root,restored,backup)
 const previous=await read(a.headers)
 assert.equal(previous.answers[0].value,'故障期间已确认')
 assert.equal(previous.attempt.ends_at,a.attempt.ends_at)
 assert.equal((await read(b.headers)).answers[0].value,'考试乙：独立答卷')
 assert.equal((await save(a.headers,body(2,'恢复后继续答题'))).status,200)
 await service.stop()
 service=null
 renameSync(join(data,'exam.db'),join(data,'保留.db'))
 const missing=spawn(exe,[data],{windowsHide:true})
 const exited=once(missing,'exit')
 let msg=''
 missing.stderr.setEncoding('utf8')
 missing.stderr.on('data',s=>{msg+=s})
 const timer=setTimeout(()=>missing.kill(),5000)
 const [code]=await exited
 clearTimeout(timer)
 assert.notEqual(code,0)
 assert.match(msg,/原数据库缺失/)
 assert.ok(!existsSync(join(data,'exam.db')))
 console.log('进程中断、原库重启、还原库续答、时间一致与原库丢失拒绝通过',binary)
}finally{
 if(browser)await browser.close()
 if(service)await service.stop()
 clear(root)
}
