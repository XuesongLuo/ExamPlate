import {strict as assert} from 'node:assert'

import Zip from 'jszip'
import {writeFileSync,copyFileSync} from 'node:fs'
import {join} from 'node:path'
import {chromium} from 'playwright'

import {withJudge} from './fixture.mjs'
let saved,pkg
export async function draw({admin,student,db,round,info}){
 const json={'content-type':'application/json'}
 async function ok(response){
  const r=await response, body=await r.text()
  assert.ok(r.ok,body.slice(0,300))
  return JSON.parse(body)
 }
 const teacher=(path,data)=>fetch(admin+'/admin/api/'+path,{method:data?'POST':'GET',headers:{...json,'x-csrf-token':info.csrf},body:JSON.stringify(data)})
 const read=headers=>ok(fetch(student+'/api/attempt',{headers}))
 if(round){
  assert.deepEqual((await read(saved.headers)).items,saved.items)
  await ok(teacher('exams/'+saved.exam+'/end',{unsubmitted:1}))
  const result=await ok(teacher('exams/'+saved.exam+'/collection'))
  assert.equal(db.prepare('SELECT count(*) n FROM grades').get().n,0)
  assert.equal((await teacher('exams/'+saved.exam+'/export')).status,404)
  assert.equal(result.papers.length,8)
  const bytes=await (await teacher('exams/'+saved.exam+'/archive')).arrayBuffer()
  const archive=await Zip.loadAsync(bytes)
  for(const p of result.papers){
   const student=p
   p.items=db.prepare('SELECT * FROM student_items WHERE attempt_id=? ORDER BY position').all(p.id)
   const path='抽题测试/'+student.class_name+'_抽题测试/'+student.student_no+'_'+student.name
   const html=await archive.file(path+'/个人试卷.html').async('string')
   assert.doesNotMatch(html,/解析|评分|总分|<script/i)
   const options=[...html.matchAll(/<div class='(?:option|chosen)'>([A-D]\. .)<\/div>/g)].map(m=>m[1])
   assert.deepEqual(options,p.items.flatMap(i=>JSON.parse(i.public_json).options.map((v,j)=>'ABCD'[j]+'. '+v)))
   assert.equal(p.items.length,4)
   for(const item of p.items){
    const q=JSON.parse(item.private_json)
    assert.deepEqual(q.options,JSON.parse(item.public_json).options)
    assert.deepEqual(q.answer.split(',').map(c=>q.options['ABCD'.indexOf(c)]).sort(),(q.kind==='单选'?['甲']:['甲','丙']).sort())
   }
  }
  pkg=await ok(teacher('exams/'+saved.exam+'/examzip',{}))
  assert.equal(pkg.manifest.exam.questions,4)
  if(process.env.EXAMPLATE_DRAW_DEMO){
   const dir=process.env.EXAMPLATE_DRAW_DEMO
   writeFileSync(join(dir,'抽题测试_学生答卷.zip'),Buffer.from(bytes))
   copyFileSync(pkg.target,join(dir,'抽题测试_离线评分.examzip'))
  }
  console.log('重启、收卷、阅卷及随机卷打包通过')
  return
 }
 for(let i=0;i<10;i++){
  await ok(teacher('questions',{cells:['R'+i,'测试',i<5?'单选':'多选','题目'+i,'甲','乙','丙','丁',i<5?'A':'A,C','2','解析'],enabled:true,update:false}))
 }
 const items=(await ok(teacher('library'))).bank.filter(x=>/^R[0-9]$/.test(x.q.code)).map(x=>x.q)
 const rules=['单选','多选'].map(kind=>({kind,points:200,count:2}))
 const plan={title:'抽题测试',items,rules}
 assert.equal((await teacher('papers',{...plan,rules:[{...rules[0],count:6},rules[1]]})).status,422)
 const browser=await chromium.launch({executablePath:process.env.CHROME_EXE})
 try{
  const page=await browser.newPage()
  page.setDefaultTimeout(6000)
  await page.goto(admin)
  const click=name=>page.getByRole('button',{name,exact:true}).click()
  await click('组卷')
  await click('随机组卷')
  await page.getByLabel('筛选课程').selectOption('测试')
  await click('加入全部匹配的可用题（10）')
  await page.getByLabel('试卷标题').fill(plan.title)
  const counts=page.getByLabel('从 5 题中抽取')
  await counts.nth(0).fill('2')
  await counts.nth(1).fill('2')
  await page.getByText('总分 8',{exact:true}).waitFor()
  await click('只保存试卷')
  await page.getByText(/抽题测试 · 随机卷/).waitFor()
  await click('查看试卷')
  await page.getByText(/候选 10 题 · 每人 4 题/).waitFor()
  await page.getByRole('dialog').getByText('复制组卷').click()
  await page.getByText('总分 8',{exact:true}).waitFor()
 }finally{await browser.close()}
 const paper=(await ok(teacher('library'))).papers.find(p=>p.title===plan.title)
 assert.equal(paper.total_cents,800)
 const exam=(await ok(teacher('exams',{title:plan.title,paper_id:paper.id,minutes:30,classes:['一班','二班']}))).id
 await ok(teacher('exams/'+exam+'/publish',{}))
 await ok(teacher('exams/'+exam+'/start',{}))
 const selections=new Set(),orders=new Set()
 for(let i=0;i<8;i++){
  const r=await fetch(student+'/api/join',{method:'POST',headers:json,body:JSON.stringify({exam_id:exam,class_name:i%2?'一班':'二班',student_no:'S'+i,name:'同学'+i})})
  assert.ok(r.ok)
  const headers={...json,cookie:r.headers.get('set-cookie').split(';')[0]}
  const data=await read(headers)
  headers['x-session-tag']=data.session_tag
  const qs=data.items
  assert.deepEqual(qs.map(q=>q.kind),['单选','单选','多选','多选'])
  assert.equal(new Set(qs.map(q=>q.id)).size,4)
  assert.equal(data.attempt.current_item_id,qs[0].id)
  assert.doesNotMatch(JSON.stringify(qs),/answer|analysis|解析/)
  assert.deepEqual((await read(headers)).items,qs)
  selections.add(qs.map(q=>q.id).sort().join())
  orders.add(qs[0].options.join())
  if(!i){saved={headers,items:qs,exam};continue}
  const changes=qs.map(q=>({item_id:q.id,flagged:false,value:q.options.flatMap((s,j)=>s==='甲'||(q.kind==='多选'&&s==='丙')?['ABCD'[j]]:[]).join(',')}))
  const submit=changes=>fetch(student+'/api/submit',{method:'POST',headers,body:JSON.stringify({base_revision:0,current_item_id:qs[0].id,request_id:crypto.randomUUID(),changes})})
  const other=Array.from({length:10},(_,j)=>'Q'+String(j+1).padStart(2,'0')).find(id=>!qs.some(q=>q.id===id))
  assert.equal((await submit([{...changes[0],item_id:other}])).status,422)
  await ok(submit(changes))
  assert.equal(db.prepare('SELECT count(*) n FROM grades WHERE attempt_id=?').get(data.attempt.id).n,0)
 }
 assert.ok(selections.size>1&&orders.size>1)
 console.log('抽题范围、选项乱序、越界拒绝、原始收卷通过')
}

export async function judge(binary,admin){
 assert.equal(pkg.manifest.snapshot.counts.grades,0)
 await withJudge(binary,pkg,async()=>{
  const base=admin+'/admin/api/exams/'+saved.exam
  const result=await (await fetch(base+'/review')).json()
  assert.equal(result.papers.length,8)
  for(const p of result.papers)assert.equal(p.total,p.student.student_no==='S0'?0:800)
  const sheet=await fetch(base+'/export'),graded=await fetch(base+'/archive')
  assert.ok(sheet.ok&&graded.ok)
  const bytes=Buffer.from(await graded.arrayBuffer())
  const zip=await Zip.loadAsync(bytes)
  assert.match(await zip.file('抽题测试/一班_抽题测试/S1_同学1/个人试卷.html').async('string'),/总分 <strong>8 分/)
  if(process.env.EXAMPLATE_DRAW_DEMO){
   const dir=process.env.EXAMPLATE_DRAW_DEMO
   writeFileSync(join(dir,'抽题测试_成绩明细.xlsx'),Buffer.from(await sheet.arrayBuffer()))
   writeFileSync(join(dir,'抽题测试_已评分答卷.zip'),bytes)
  }
  console.log('ExamJudge 独立判分、成绩表与已评分答卷通过')
 })
}
