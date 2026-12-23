import assert from 'node:assert/strict'
import {readFileSync,copyFileSync} from 'node:fs'
import {spawn} from 'node:child_process'
import {once} from 'node:events'
import {chromium} from 'playwright'
import {join} from 'node:path'
import {temp,start,clear,teacher,student,binary} from './fixture.mjs'
import {sources} from '../question-bank/solidity/practice.mjs'
import * as practice from '../question-bank/solidity/practice.mjs'
import * as base from '../question-bank/solidity/questions.mjs'
import {testRows} from '../question-bank/solidity/contract-tests.mjs'
import JSZip from 'jszip'

import {mistakes} from '../question-bank/solidity/mistakes.mjs'
import {algorithms} from '../question-bank/solidity/algorithms.mjs'

const root=temp()
const api=teacher+'/admin/api/'
const json={'content-type':'application/json'}
async function ok(request){
 const r=await request,text=await r.text()
 assert.ok(r.ok,r.status+' '+text.slice(0,300))
 return JSON.parse(text)
}
let app
async function openJudge(pkg,run){
 const exe=join(root,'ExamJudge.exe')
 copyFileSync(binary,exe)
 const proc=spawn(exe,[pkg.target],{cwd:root,windowsHide:true})
 const exit=once(proc,'exit')
 proc.stderr.pipe(process.stderr)
 try{
  await once(proc.stdout,'data',{signal:AbortSignal.timeout(12000)})
  const info=await ok(fetch(api+'status'))
  assert.ok(info.exam_judge)
  await run(info)
 }finally{
  if(proc.exitCode===null)proc.kill()
  await exit
 }
}
// No catalog entry. Exercise both reference gating and post-verification failures.
async function faults(admin){
 const answer='pragma solidity ^0.8.20; contract Meter { function value() external pure returns(uint){ return 7; } }'
 const source=`import {ethers} from 'hardhat'
 import {expect} from 'chai'
 let m:any
 beforeEach(async()=>{m=await ethers.deployContract('Meter')})
 it('R1',async()=>{expect(await m.value()).to.equal(7n)})
 it('R2',async()=>{expect(await m.getAddress()).to.be.a('string')})`
 const scripts=[source.replace('7n','9n'),source.replace('R2','R1'),source.replace("expect(await m.value()).to.equal(7n)","await m.value(); if(await m.value()===8n) throw Error('script fault')"),source,null]
 const rubric=[{name:'返回值',points:300},{name:'部署',points:200}]
 for(const [i,code] of scripts.entries()){
  const coding={language:'Solidity',mode:'独立编程',version:'0.8.30',rubric,contract_test:code?{target:'Meter',filename:'Meter.test.ts',rules:['R1','R2'],source:code}:undefined}
  await admin('questions',{cells:['M0'+i,'合约','编程','模拟仪表 '+i,'','','','',answer,'5',''],coding,enabled:true,update:false})
 }
 const items=(await admin('library')).bank.map(x=>x.q).sort((a,b)=>a.code.localeCompare(b.code))
 const paper=await admin('papers',{title:'合成异常回归',items})
 const {id:exam}=await admin('exams',{title:'仪表测试',paper_id:paper.id,classes:['模拟班','二班'],minutes:30})
 for(const op of ['publish','start'])await admin('exams/'+exam+'/'+op,{})
 for(const n of [1,2]){
 const res=await fetch(student+'/api/join',{method:'POST',headers:json,body:JSON.stringify({exam_id:exam,student_no:'100'+n,name:'模拟'+n,class_name:n===1?'模拟班':'二班'})})
 assert.ok(res.ok,await res.text())
 const headers={...json,cookie:res.headers.get('set-cookie').split(';')[0]}
 const a=await ok(fetch(student+'/api/attempt',{headers}))
 headers['x-session-tag']=a.session_tag
 const changes=a.items.map(it=>({item_id:it.id,value:n===2?answer:answer.replace('return 7','return 8'),flagged:false}))
 await ok(fetch(student+'/api/submit',{method:'POST',headers,body:JSON.stringify({current_item_id:changes[0].item_id,changes,base_revision:0,request_id:crypto.randomUUID()})}))
 }
 await admin('exams/'+exam+'/end',{unsubmitted:0})
 const pkg=await admin('exams/'+exam+'/examzip',{})
 await app.stop();app=null
 await openJudge(pkg,async info=>{
  const post=(path,data)=>fetch(api+'judge'+path,{method:'POST',headers:{...json,'x-csrf-token':info.csrf},body:JSON.stringify(data)})
  const browser=await chromium.launch({executablePath:process.env.CHROME_EXE})
  try{
   const page=await browser.newPage()
   let runs=0
   page.on('request',r=>{if(r.url().includes('/judge/local/'))runs++})
   await page.goto(teacher)
   await page.getByRole('button',{name:'判题',exact:true}).click()
   const batch=page.getByTestId('exam-batch')
   const run=async()=>{
    await batch.getByRole('button',{name:'一键判全部编程题'}).click()
    await page.locator('[role=status]').filter({hasText:'整卷判题结束'}).waitFor({timeout:150000})
    await page.waitForSelector('[data-testid=exam-batch] nav:first-child button:enabled')
    assert.equal(await page.locator('h1 ~ p[role=alert]').count(),0,await page.locator('body').innerText())
   }
   await run()
   assert.equal(runs,8)
   assert.match(await batch.innerText(),/人工处理（7）/)
   await batch.getByRole('button',{name:'可 AI 复核（1）'}).click()
   assert.match(await batch.innerText(),/模拟班.*1001/)
   await page.reload()
   await page.getByRole('button',{name:'判题',exact:true}).click()
   await batch.getByRole('button',{name:'人工处理（7）'}).waitFor()
   await run()
   assert.equal(runs,8)
  }finally{await browser.close()}
  const {versions}=await ok(fetch(api+'judge'))
  assert.equal(versions.length,4)
  for(const [id,,,verified] of versions){
   assert.equal((await post('/'+id,{op:'dispatch'})).status,422)
   if(!verified)assert.equal((await post('/'+id,{op:'queue'})).status,422)
  }
  const {papers}=await ok(fetch(api+'exams/'+exam+'/review'))
  for(const p of papers)assert.deepEqual(p.items.map(x=>x.grade.total),p.student.student_no==='1001'?[null,null,null,200,null]:[null,null,500,500,null])
  const partial=papers.find(p=>p.student.student_no==='1001')
  const it=partial.items[3]
  const board=()=>ok(fetch(api+'judge/batch/'+exam))
  assert.equal((await board()).filter(r=>r.eligible).length,1)
  await ok(fetch(api+'attempts/'+partial.student.id+'/grades',{method:'PUT',headers:{...json,'x-csrf-token':info.csrf},body:JSON.stringify({version:it.grade.version,item_id:it.item_id,status:'已确认',scores:[100,200],comment:'人工核对',notes:[],reason:'手动调整'})}))
  assert.equal((await board()).filter(r=>r.eligible).length,0)
  console.log('两班整卷执行、参考与学生故障隔离、禁止外派、重开不重跑及教师接管后取消 AI 标记通过')
 })
}
async function practiceArchive({admin,info}){
 for(const file of ['Solidity','Solidity-Practice']){
  const body=readFileSync('question-bank/solidity/'+file+'.xlsx')
  await ok(fetch(api+'imports/confirm/questions',{method:'POST',headers:{'x-csrf-token':info.csrf},body}))
 }
 const items=(await admin('library')).bank.map(x=>x.q).filter(q=>q.coding).sort((a,b)=>a.code.localeCompare(b.code))
 assert.equal(items.length,28)
 const frozen=new Map()
 for(const bank of [base,practice]){
  for(const [code,target,,filename,rules,source] of testRows(bank.rows,bank.rub).slice(1)){
   const expected={target,filename,rules:rules.split(','),source}
   assert.deepEqual(items.find(q=>q.code===code).coding.contract_test,expected)
   frozen.set(filename,expected)
  }
 }
 items.find(q=>q.code==='SOL-X005').points=601
 const paper=await admin('papers',{title:'专项动态评分',items})
 const {id}=await admin('exams',{title:'合成答卷',paper_id:paper.id,classes:['模拟一班'],minutes:30})
 for(const op of ['publish','start'])await admin('exams/'+id+'/'+op,{})
 for(const n of [1,2,3]){
  const res=await fetch(student+'/api/join',{method:'POST',headers:json,body:JSON.stringify({exam_id:id,student_no:'000'+n,name:'模拟'+n,class_name:'模拟一班'})})
  assert.ok(res.ok,await res.text())
  const headers={...json,cookie:res.headers.get('set-cookie').split(';')[0]}
  const attempt=await ok(fetch(student+'/api/attempt',{headers}))
  assert.doesNotMatch(JSON.stringify(attempt),/contract_test|\.test\.cjs|BrowserProvider/)
  headers['x-session-tag']=attempt.session_tag
  const changes=[]
  for(const [i,q] of items.entries()){
   const src=sources[Number(q.code.slice(-3))-1]
   let value=q.answer+' // 合成答卷'
   if(n===1){
    if(q.coding.mode==='程序补全')value={blank_1:src.fixes[0],blank_2:src.fixes[1]}
    else if(q.code.startsWith('SOL-X')&&q.coding.mode==='独立编程'){
     value=src.template.replace('// TODO',algorithms[Number(q.code.slice(-3))][0])
     if(q.code==='SOL-X009')value=value.replace(/\bi\b/g,'cursor').replace(/\bj\b/g,'mirror')
    }
   }else if(n===2){
    if(q.code==='SOL-X005')value={blank_1:src.fixes[0],blank_2:'a[i] >= k'}
    else if(q.code==='SOL-B037'||q.code==='SOL-X020'){
     const [from,to]=mistakes[q.code.slice(4)]
     value=q.answer.replace(from,to)
    }else continue
   }else if(q.code==='SOL-B037')value='pragma solidity ^0.8.20; contract Registry { uint x = ; }'
   else continue
   changes.push({item_id:attempt.items[i].id,value,flagged:false})
  }
  await ok(fetch(student+'/api/submit',{method:'POST',headers,body:JSON.stringify({current_item_id:'Q01',changes,base_revision:0,request_id:crypto.randomUUID()})}))
 }
 await admin('exams/'+id+'/end',{unsubmitted:0})
 const raw=await fetch(api+'exams/'+id+'/archive')
 assert.ok(raw.ok)
 const zip=await JSZip.loadAsync(await raw.arrayBuffer())
 for(const entry of Object.values(zip.files)){
  if(!entry.dir)assert.doesNotMatch(await entry.async('string'),/contract_test|\.test\.cjs|BrowserProvider/)
 }
 const pkg=await admin('exams/'+id+'/examzip',{})
 const candidates=items.filter(q=>q.code.startsWith('SOL-X')&&q.points!==601)
 // Exercise the TypeScript loader through the same archive boundary on drawn papers.
 for(const q of candidates){
  const t=q.coding.contract_test
  t.filename=t.filename.replace(/\.cjs$/,'.ts')
  t.source="const marker: number = 42\n"+t.source
  await admin('questions',{cells:[q.code.replace('SOL-','TS-'),'合约','编程',q.prompt,'','','','',q.answer,String(q.points/100),''],coding:q.coding,enabled:true,update:false})
 }
 const pool=(await admin('library')).bank.map(x=>x.q).filter(q=>q.code.startsWith('TS-X'))
 const random=await admin('papers',{title:'随机专项',items:pool,rules:[800,1200,2000].map(points=>({kind:'编程',count:2,points}))})
 const draw=(await admin('exams',{title:'随机评阅',paper_id:random.id,classes:['模拟二班'],minutes:30})).id
 for(const op of ['publish','start'])await admin('exams/'+draw+'/'+op,{})
 const joined=await fetch(student+'/api/join',{method:'POST',headers:json,body:JSON.stringify({exam_id:draw,student_no:'1234',name:'随机模拟',class_name:'模拟二班'})})
 assert.ok(joined.ok,await joined.text())
 const headers={...json,cookie:joined.headers.get('set-cookie').split(';')[0]}
 const attempt=await ok(fetch(student+'/api/attempt',{headers}))
 headers['x-session-tag']=attempt.session_tag
 const changes=attempt.items.map(it=>{
  const q=pool.find(x=>x.prompt===it.prompt)
  const src=sources[Number(q.code.slice(-3))-1]
  return {item_id:it.id,value:q.coding.mode==='程序补全'?{blank_1:src.fixes[0],blank_2:src.fixes[1]}:q.answer,flagged:false}
 })
 await ok(fetch(student+'/api/submit',{method:'POST',headers,body:JSON.stringify({current_item_id:changes[0].item_id,changes,base_revision:0,request_id:crypto.randomUUID()})}))
 await admin('exams/'+draw+'/end',{unsubmitted:0})
 const drawn=await admin('exams/'+draw+'/examzip',{})
 await app.stop();app=null
 async function runQuestion(info,q){
  const post=(path,data)=>ok(fetch(api+'judge'+path,{method:'POST',headers:{...json,'x-csrf-token':info.csrf},body:JSON.stringify(data)}))
  const {environment}=await post('/environment/Solidity',{})
  const cases=q.rubric.map((r,i)=>({rule:i,points:r.points,public:false,input:q.contract_test.rules[i],expected:'PASS'}))
  const {id:v}=await post('',{exam:q.exam,item:q.item,config:{environment,seconds:20,memory:768,cases}})
  const get=()=>ok(fetch(api+'judge/'+v))
  const run=async j=>{
   const result=await post('/local/'+v,{job:j.id})
   assert.equal(result.state,'已完成',q.contract_test.filename+' '+JSON.stringify(result))
  }
  await run((await get()).jobs[0])
  await post('/'+v,{op:'queue'})
  for(const j of (await get()).jobs.filter(j=>j.attempt))await run(j)
  const {jobs}=await get()
  for(const job of jobs)assert.ok(job.details.every(d=>d.local&&(d.status==='编译错误'?job.details[0].build?.isolated:d.run?.isolated)),q.item)
  console.log(q.contract_test.filename,jobs.map(j=>j.scores).filter(Boolean))
 }
 await openJudge(pkg,async info=>{
  const {items:questions}=await ok(fetch(api+'judge'))
  assert.equal(questions.length,28)
  const read=()=>ok(fetch(api+'exams/'+id+'/review'))
  assert.ok((await read()).papers.every(p=>p.items.every(i=>i.grade.total===null)))
  const browser=await chromium.launch({executablePath:process.env.CHROME_EXE})
  try{
   const page=await browser.newPage()
   await page.goto(teacher)
   await page.getByRole('button',{name:'判题',exact:true}).click()
   await page.getByText(/教师测试文件.*SOL-B037/).click()
   assert.equal(await page.getByTestId('contract-test').innerText(),items[0].coding.contract_test.source)
   await page.getByRole('button',{name:'验证并开始本机判题'}).click()
   await page.getByText(/本轮结束/).or(page.getByRole('alert')).first().waitFor({timeout:120000})
   assert.match((await page.locator('[role=status],[role=alert]').allTextContents()).join(' '),/完成 3 份/)
  }finally{await browser.close()}
  for(const q of questions){
   assert.deepEqual(q.contract_test,frozen.get(q.contract_test.filename))
   assert.ok(frozen.delete(q.contract_test.filename))
   if(q.item!=='Q01')await runQuestion(info,q)
  }
  assert.equal(frozen.size,0)
  const papers=(await read()).papers
  const paper=n=>papers.find(p=>p.student.student_no==='000'+n)
  for(const it of paper(1).items){
   const q=JSON.parse(it.private_json)
   assert.equal(it.grade.total,q.points,q.code)
   assert.deepEqual(JSON.parse(it.grade.scores),q.coding.rubric.map(r=>r.points))
  }
  for(const it of paper(2).items){
   const q=JSON.parse(it.private_json)
   const missed={'SOL-B037':3,'SOL-X020':3,'SOL-X005':1}[q.code]
   if(missed===undefined)assert.equal(it.grade.total,null)
   else assert.deepEqual(JSON.parse(it.grade.scores),q.coding.rubric.map((r,i)=>i===missed?0:r.points),q.code)
  }
  assert.equal(paper(3).items[0].grade.total,0)
  const it=paper(1).items[0]
  await ok(fetch(api+'attempts/'+paper(1).student.id+'/grades',{method:'PUT',headers:{...json,'x-csrf-token':info.csrf},body:JSON.stringify({version:it.grade.version,item_id:it.item_id,status:'已确认',scores:JSON.parse(it.grade.scores).map(()=>0),comment:'人工核对',notes:[],reason:'验证教师接管'})}))
  await runQuestion(info,questions[0])
 })
 await openJudge(pkg,async()=>{
  const p=(await ok(fetch(api+'exams/'+id+'/review'))).papers.find(p=>p.student.student_no==='0001')
  assert.equal(p.items[0].grade.comment,'人工核对')
  assert.equal(p.items[0].grade.total,0)
  assert.ok(p.items.slice(1).every(i=>i.grade.total>0))
  console.log('教师改分、重判及重开保分通过')
 })
 await openJudge(drawn,async info=>{
  const read=()=>ok(fetch(api+'exams/'+draw+'/review'))
  const chosen=new Set((await read()).papers[0].items.map(i=>i.item_id))
  for(const q of (await ok(fetch(api+'judge'))).items)if(chosen.has(q.item)){
   assert.match(q.contract_test.filename,/\.ts$/)
   await runQuestion(info,q)
  }
  const p=(await read()).papers[0]
  assert.equal(p.total,8000)
  assert.equal(p.items.length,6)
  assert.ok((await fetch(api+'exams/'+draw+'/export')).ok)
  console.log('随机抽题及分项成绩导出通过')
 })
}

try{
 app=await start(root,join(root,'data'),join(root,'backup'))
 if(process.argv.includes('--faults'))await faults(app.admin)
 else await practiceArchive(app)
}finally{await app?.stop();clear(root)}
