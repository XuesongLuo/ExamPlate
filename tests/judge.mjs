import {readFileSync,writeFileSync} from 'node:fs'
import {DatabaseSync} from 'node:sqlite'
import Zip from 'jszip'
import {strict as assert} from 'node:assert'
import {join} from 'node:path'
import {createServer} from 'node:http'
import {temp,clear,start,student,teacher} from './fixture.mjs'
const root=temp(),data=join(root,'判题测试'),backup=join(root,'独立备份')
let app,mock
const calls=[]
const mockAI=process.argv.includes('--mock-ai')
try{
 if(mockAI){
  mock=createServer(async(req,res)=>{
   const bytes=[]
   for await(const b of req)bytes.push(b)
   calls.push(JSON.parse(Buffer.concat(bytes).toString()))
   const content=JSON.stringify({items:[{rule:0,cents:calls.length===1?600:450,reason:'循环条件有误'}]})
   res.end(JSON.stringify({choices:[{finish_reason:'stop',message:{content}}]}))
  })
  await new Promise((resolve,reject)=>mock.once('error',reject).listen(18082,'127.0.0.1',resolve))
 }
 app=await start(root,data,backup)
 const admin=app.admin
 const rubric=[5,2].map((v,i)=>({points:v*100,name:['功能','结构'][i],guide:'私有规则'}))
 const coding={language:'Java',mode:'独立编程',template:'class Main {}',rubric}
 await admin('questions',{cells:['J1','Java','编程','求偶数和','','','','','私有答案','7',''],coding,enabled:true,update:false})
 const items=(await admin('library')).bank.map(x=>x.q)
 const paper=await admin('papers',{title:'判题测试',items})
 const {id:exam}=await admin('exams',{title:'机房演练',paper_id:paper.id,classes:['测试班'],minutes:30})
 assert.equal((await admin('cases')).items[0].item,'Q01')
 assert.equal((await fetch(student+'/admin/api/judge')).status,404)
 assert.equal((await fetch(teacher+'/admin/api/judge',{method:'POST'})).status,403)
 const config={image:'a'.repeat(64),memory:512,seconds:10,cases:[0,100,200,200].map((points,i)=>({input:['demo','negative','mixed','zero'][i],expected:'SECRET'+i,rule:0,public:!i,points}))}
 const create=()=>admin('cases',{exam,item:'Q01',config})
 config.cases[1].points=99
 await assert.rejects(create)
 config.cases[1].points=100
 const {id}=await create()
 const alternative=await admin('papers',{title:'替换卷',items})
 await assert.rejects(admin('exams/'+exam+'/edit',{title:'替换卷测试',paper_id:alternative.id,classes:['测试班'],minutes:30,revision:0}),/已配置判题用例/)
 assert.equal((await admin('library')).exams[0].paper_id,paper.id)
 assert.equal((await fetch(teacher+'/admin/api/judge')).status,404)
 assert.equal((await admin('cases/'+id)).jobs.length,0)
 await admin('exams/'+exam+'/publish',{})
 await admin('exams/'+exam+'/start',{})
 const headers={'content-type':'application/json'}
 const r=await fetch(student+'/api/join',{method:'POST',headers,body:JSON.stringify({exam_id:exam,student_no:'0001',class_name:'测试班',name:'模拟甲'})})
 headers.cookie=r.headers.get('set-cookie').split(';')[0]
 const a=await (await fetch(student+'/api/attempt',{headers})).json()
 assert.doesNotMatch(JSON.stringify(a),/SECRET|私有|negative/)
 headers['x-session-tag']=a.session_tag
 const submit=await fetch(student+'/api/submit',{method:'POST',headers,body:JSON.stringify({base_revision:0,request_id:crypto.randomUUID(),current_item_id:'Q01',changes:[{item_id:'Q01',value:'class Main { int value; }',flagged:false}]})})
 assert.equal(submit.status,200)
 {
  const join=await fetch(student+'/api/join',{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({exam_id:exam,student_no:'0002',class_name:'测试班',name:'模拟乙'})})
  const secondHeaders={'content-type':'application/json',cookie:join.headers.get('set-cookie').split(';')[0]}
  secondHeaders['x-session-tag']=(await (await fetch(student+'/api/attempt',{headers:secondHeaders})).json()).session_tag
  const response=await fetch(student+'/api/submit',{method:'POST',headers:secondHeaders,body:JSON.stringify({base_revision:0,request_id:crypto.randomUUID(),current_item_id:'Q01',changes:[{item_id:'Q01',value:'class Main { int value2; }',flagged:false}]})})
  assert.equal(response.status,200)
 }
 await admin('exams/'+exam+'/end',{unsubmitted:0})
 const out=await admin('exams/'+exam+'/examzip',{})
 assert.equal(out.manifest.snapshot.counts.grades,0)
 const packed=await Zip.loadAsync(readFileSync(out.target),{checkCRC32:true})
 const path=join(root,'核对用例.db')
 writeFileSync(path,await packed.file('review.db').async('nodebuffer'))
 const db=new DatabaseSync(path,{readOnly:true})
 try{
  assert.equal(out.manifest.exam.case_versions,1)
  const row=db.prepare('SELECT config FROM judge_versions WHERE id=?').get(id)
  assert.equal(JSON.parse(row.config).cases[1].expected,'SECRET1')
  assert.equal(db.prepare('SELECT count(*) n FROM judge_jobs WHERE token IS NOT NULL').get().n,0)
  assert.match(db.prepare('SELECT private_json FROM exam_items').get().private_json,/私有答案/)
  assert.match(db.prepare('SELECT value FROM snapshots').get().value,/int value/)
 }finally{db.close()}
 // Create an independent package for result isolation without grading on ExamPlate.
 const otherRoot=join(root,'另一场')
 await app.stop();app=await start(root,otherRoot,join(root,'备份2'))
 const otherAdmin=app.admin
 await otherAdmin('questions',{cells:['J1','Java','编程','求偶数和','','','','','私有答案','7',''],coding,enabled:true,update:false})
 const peerPaper=await otherAdmin('papers',{title:'另一份',items})
 const peerExam=await otherAdmin('exams',{title:'独立场次',paper_id:peerPaper.id,classes:['测试班'],minutes:30})
 assert.equal(peerExam.id,exam)
 await otherAdmin('cases',{exam,item:'Q01',config})
 for(const op of ['publish','start'])await otherAdmin('exams/'+exam+'/'+op,{})
 await fetch(student+'/api/join',{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({exam_id:exam,student_no:'0003',class_name:'测试班',name:'模拟丙'})})
 await otherAdmin('exams/'+exam+'/end',{unsubmitted:1})
 const other=await otherAdmin('exams/'+exam+'/examzip',{})
 await app.stop();app=null
 const {checkArchive}=await import('./archive-results.mjs')
 await checkArchive(root,out.target,other.target,exam,config,mockAI)
 console.log('考试包内编程源码、用例版本、原始答卷与独立判题通过')
}finally{
 mock?.close()
 if(app)await app.stop()
 clear(root)
}
