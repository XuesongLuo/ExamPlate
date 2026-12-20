import {strict as assert} from 'node:assert'
import {join} from 'node:path'
import {mkdirSync} from 'node:fs'
import {DatabaseSync} from 'node:sqlite'
import {chromium} from 'playwright'
import {temp,clear,start,teacher,student} from './fixture.mjs'

const root=temp(),data=join(root,'数据'),backup=join(root,'备份')
const api=(...args)=>app.admin(...args)
const library=()=>api('library')
const item={cells:['J01','Java','简答','请解释多态。','','','','','原始参考答案','10','原始解析'],enabled:true,update:false}
let app,browser
try{
 let first=start
 if(process.env.EXAMPLATE_PREVIOUS){
  const current=process.env.EXAMPLATE_BINARY
  process.env.EXAMPLATE_BINARY=process.env.EXAMPLATE_PREVIOUS
  first=(await import('./fixture.mjs?previous')).start
  if(current)process.env.EXAMPLATE_BINARY=current
  else delete process.env.EXAMPLATE_BINARY
 }
 app=await first(root,data,backup)
 await api('questions',item)
 const original=(await library()).bank[0].q
 const {id:paper}=await api('papers',{title:'Java 基础卷',items:[original]})
 const plan={paper_id:paper,title:'模拟一班期末',classes:['模拟一班'],minutes:45}
 const {id:old}=await api('exams',plan)
 const {id:draft}=await api('exams',{...plan,title:'待调整草稿'})
 for(const op of ['publish','start'])await api('exams/'+old+'/'+op,{})
 const headers={'content-type':'application/json'}
 const joinStudent=await fetch(student+'/api/join',{method:'POST',headers,body:JSON.stringify({exam_id:old,class_name:'模拟一班',student_no:'0001',name:'合成甲'})})
 headers.cookie=joinStudent.headers.get('set-cookie').split(';')[0]
 const attempt=async()=> (await fetch(student+'/api/attempt',{headers})).json()
 headers['x-session-tag']=(await attempt()).session_tag
 const submit=await fetch(student+'/api/submit',{method:'POST',headers,body:JSON.stringify({request_id:crypto.randomUUID(),base_revision:0,current_item_id:'Q01',changes:[{item_id:'Q01',value:'升级前答案',flagged:false}]})})
 assert.equal(submit.status,200)
 await api('exams/'+old+'/end',{unsubmitted:0})
 const receipt=await attempt()
 await app.stop()
 app=await start(root,data,backup)
 const snapshot=async id=>(await api('papers/'+id)).items
 assert.deepEqual(await snapshot(paper),[original])
 assert.deepEqual(await attempt(),receipt)
 assert.equal((await api('exams/'+old+'/review')).papers[0].items[0].value,'升级前答案')
 assert.equal((await fetch(student+'/admin/api/papers/'+paper)).status,404)
 const route='exams/'+draft+'/'
 assert.equal((await fetch(teacher+'/admin/api/'+route+'cancel',{method:'POST',headers:{'content-type':'application/json'},body:'{}'})).status,403)
 const update={...item,update:true,enabled:false,cells:item.cells.map((x,i)=>i===3?'新版多态问题':x)}
 await api('questions',update)
 await assert.rejects(api('questions',update),/已被修改/)
 await assert.rejects(api('papers',{title:'非法替换',source_id:paper,items:[{...original,prompt:'伪造'}]}))
 assert.deepEqual(await snapshot(paper),[original])
 console.log('原场次、回执和答卷保留，题库版本冲突、试卷快照与学生访问隔离通过')

 const db=new DatabaseSync(join(data,'exam.db'))
 try{
  db.prepare('INSERT INTO rosters(name,entries) VALUES(?,?)').run('模拟名单',JSON.stringify(['甲','乙'].map((n,i)=>({line:i+2,cells:[n,'00'+i,'合成'+n]}))))
  await api(route+'edit',{...plan,classes:['甲'],roster_id:1})
  await assert.rejects(api(route+'edit',{...plan,revision:1,classes:['丙'],roster_id:1}),/未覆盖/)
  const students=()=>db.prepare('SELECT student_no FROM roster WHERE exam_id=?').all(draft).map(x=>x.student_no)
  assert.deepEqual(students(),['000'])
  await api(route+'edit',{...plan,revision:1,classes:['乙'],roster_id:1})
  assert.deepEqual(students(),['001'])
  for(const op of ['edit','cancel','publish'])await assert.rejects(api(route+op,{...plan,revision:1}))
  await api(route+'edit',{...plan,revision:2})
  assert.deepEqual(students(),[])
 }finally{db.close()}
 console.log('名单重建、校验失败回滚、自由登记及过期操作拒绝通过')
 browser=await chromium.launch({executablePath:process.env.CHROME_EXE})
 const t=await browser.newPage({viewport:{width:1366,height:768}})
 t.setDefaultTimeout(8000)
 const errors=[]
 t.on('pageerror',e=>errors.push(e.message))
 t.on('dialog',d=>d.accept())
 const click=(name,scope=t)=>scope.getByRole('button',{name,exact:true}).click()
 const field=name=>t.getByLabel(name,{exact:true})
 const shot=async name=>{await t.evaluate(()=>scrollTo(0,0));await t.screenshot({path:'target/management/'+name+'.png'})}
 mkdirSync('target/management',{recursive:true})
 await t.goto(teacher)
 await click('题库')
 await t.getByRole('combobox',{name:'启用状态'}).selectOption('disabled')
 await t.getByRole('combobox',{name:'筛选课程'}).selectOption('Java')
 await t.getByText('新版多态问题',{exact:true}).waitFor()
 await click('复制')
 await field('题号').fill('J02')
 await click('保存题目')
 await t.getByText('J02',{exact:false}).first().waitFor()
 assert.equal((await library()).bank.length,2)
 await shot('bank')
 await click('试卷')
 await click('查看试卷')
 const modal=t.getByRole('dialog')
 await modal.getByText('请解释多态。').waitFor()
 assert.equal(await modal.getByText(/原始参考答案/).count(),0)
 await modal.getByRole('checkbox').check()
 await modal.getByText(/原始参考答案/).waitFor()
 await shot('paper')
 await click('复制组卷',modal)
 await field('试卷标题').fill('补考卷')
 await field('卷面分值').fill('12')
 await click('只保存试卷')
 const copyRow=t.getByRole('row').filter({hasText:'补考卷'})
 await copyRow.waitFor()
 const copy=(await library()).papers[0]
 assert.equal(copy.total_cents,1200)
 assert.deepEqual(await snapshot(copy.id),[{...original,points:1200}])
 assert.deepEqual(await snapshot(paper),[original])
 await click('创建场次',copyRow)
 await field('允许班级').fill('模拟一班')
 await click('创建草稿')
 await t.getByText(/已创建考试草稿/).waitFor()
 const current=(await library()).exams[0].id
 const card=t.locator('.exam-row').filter({hasText:'#'+current+' '})
 await click('修改草稿',card)
 await field('考试名称').fill('模拟补考')
 await field('时长（分钟）').fill('75')
 await click('保存修改')
 await t.getByText(/已更新草稿/).waitFor()
 assert.equal((await library()).exams[0].minutes,75)
 await shot('exams')
 await click('作废草稿',card)
 await t.getByText(/草稿已作废/).waitFor()
 const link='exams/'+current+'/'
 await assert.rejects(api(link+'publish',{revision:2}))
 await assert.rejects(api(link+'edit',{...plan,revision:2}))
 await field('场次状态').selectOption('cancelled')
 await click('恢复草稿',card)
 await t.getByText('已恢复为草稿。').waitFor()
 await field('场次状态').selectOption('')
 await click('发布试卷',card)
 await card.getByText('待开考',{exact:true}).waitFor()
 for(const op of ['edit','cancel','restore'])await assert.rejects(api(link+op,{...plan,revision:3}))
 await click('开始考试',card)
 await card.getByText('进行中',{exact:true}).waitFor()
 await assert.rejects(api(link+'cancel',{revision:3}))
 await assert.rejects(api('exams/'+old+'/edit',plan))
 assert.deepEqual(await attempt(),receipt)
 await click('复制场次',card)
 assert.equal(await field('考试名称').inputValue(),'模拟补考（副本）')
 await click('创建草稿')
 await t.getByText(/已创建考试草稿/).waitFor()
 const cloned=(await library()).exams[0]
 assert.equal(cloned.status,'draft')
 assert.equal(cloned.paper_id,copy.id)
 assert.equal(cloned.minutes,75)
 assert.notEqual(cloned.id,current)
 assert.equal(cloned.ends_at,null)
 assert.deepEqual(errors,[])
 console.log('题目复制、试卷查看和另存、场次创建、修改、作废恢复、发布开考与冻结保护通过')
}finally{await browser?.close();await app?.stop();clear(root)}
