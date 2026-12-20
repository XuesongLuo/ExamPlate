import {strict as assert} from 'node:assert'
import {createRequire} from 'node:module'
const require=createRequire(import.meta.url)
const {chromium}=require('playwright')
const zip=require('jszip')
const types=['单选','多选','判断','填空','简答','编程']
const rows=types.map((type,i)=>['K'+i,'Java',type,'题干'+i,...(i<2?['甲','乙','丙','丁']:['','','','']),['A','A,C','对','','',''][i],'2.25','私密解析'])
const roster=['一班','0012','模拟学生']
let cookie
export async function publishing({admin,student,db,round,info}){
 const attempt=async()=> (await fetch(student+'/api/attempt',{headers:{cookie}})).json()
 if(round){
  assert.equal((await attempt()).items.length,6)
  assert.equal((await attempt()).answers.length,6)
  console.log('正式卷重启读取通过')
  return
 }
 const base=admin+'/admin/api/'
 const post=(path,body)=>fetch(base+path,{method:'POST',headers:{'x-csrf-token':info.csrf,'content-type':'application/json'},body:Buffer.isBuffer(body)?body:JSON.stringify(body)})
 async function xlsx(kind,list){
  const file=await zip.loadAsync(await (await fetch(base+'templates/'+kind)).arrayBuffer())
  const path='xl/worksheets/sheet1.xml'
  const xml=await file.file(path).async('string')
  const append=list.map((row,i)=>'<row r="'+(i+2)+'">'+row.map((s,j)=>{
   const addr=String.fromCharCode(65+j)+(i+2)
   return typeof s==='number'?'<c r="'+addr+'"><v>'+s+'</v></c>':'<c r="'+addr+'" t="inlineStr"><is><t>'+s+'</t></is></c>'
  }).join('')+'</row>').join('')
  file.file(path,xml.replace('</sheetData>',append+'</sheetData>').replace(/<dimension [^>]*\/>/,''))
  return file.generateAsync({type:'nodebuffer'})
 }
 for(const [kind,bad] of [['questions',[rows[0],rows[0],['X','Java','单选','题','甲','乙','丙','丁','Z',3,''],['Y','Java','判断','','','','','','对',1,'']]],['roster',[roster,['二班',12,'模拟学生'],roster]]]){
  const data=await xlsx(kind,bad)
  const result=await (await post('imports/preview/'+kind,data)).json()
  assert.match(result.errors.join(','),/第 3 行/)
  assert.match(result.errors.join(','),/第 4 行/)
  if(kind==='questions')assert.match(result.errors.join(','),/第 5 行/)
  assert.equal((await post('imports/confirm/'+kind,data)).status,422)
 }
 assert.equal(db.prepare('SELECT count(*) n FROM questions').get().n,0)
 assert.equal(db.prepare('SELECT count(*) n FROM rosters').get().n,0)
 console.log('错误行定位、数字学号拒绝、整批回滚通过')
 const browser=await chromium.launch({executablePath:process.env.CHROME_EXE})
 try{
 const t=await browser.newPage()
 t.setDefaultTimeout(5000)
 t.on('dialog',d=>d.accept())
 t.on('pageerror',console.error)
 await t.goto(admin)
 const button=(p,name)=>p.getByRole('button',{name,exact:true})
 const click=name=>button(t,name).click()
 await click('题库')
 await click('手工录题')
 for(const [k,v] of [['题号','K5'],['课程','Java'],['题干','题干5'],['分值','2.25']])await t.getByLabel(k,{exact:true}).fill(v)
 await t.getByRole('combobox').first().selectOption('编程')
 await click('保存题目')
 await t.getByText('题干5').waitFor()
 await click('导入')
 for(const [kind,list] of [['questions',rows.slice(0,5)],['roster',[roster]]]){
  await t.getByLabel('模板类型').selectOption(kind)
  await t.locator('input[type=file]').setInputFiles({name:'test.xlsx',mimeType:'application/octet-stream',buffer:await xlsx(kind,list)})
  await click('确认导入')
  await t.getByText('已导入 '+list.length+' 条记录',{exact:false}).waitFor()
 }
 await click('组卷')
 await t.getByLabel('试卷标题').fill('六题演练')
 for(let i=0;i<6;i++)await t.getByRole('row').filter({hasText:'题干'+i}).getByText('选入').click()
 await t.getByLabel('卷面分值').first().fill('3.25')
 await t.getByText('总分 14.5').waitFor()
 await click('学生视角预览')
 await click('保存试卷并创建场次')
 await t.getByLabel('允许班级').fill('一班')
 await t.getByLabel('登记方式').selectOption({index:1})
 await click('创建草稿')
 await click('发布试卷')
 await button(t,'开始考试').waitFor()
 const id=db.prepare('SELECT id FROM exams WHERE paper_id IS NOT NULL').get().id
 const join=(c,n)=>fetch(student+'/api/join',{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({exam_id:id,class_name:c,student_no:n,name:'模拟学生'})})
 assert.equal((await join('一班','0012')).status,403)
 assert.equal((await (await fetch(student+'/api/exams')).json()).length,0)
 assert.equal((await post('questions',{cells:rows[0].map((x,i)=>i===3?'已被修改':x),enabled:true,update:true})).status,200)
 await click('开始考试')
 await t.locator('.exam-row').getByText('进行中').waitFor()
 assert.equal((await join('二班','0012')).status,403)
 assert.equal((await join('一班','12')).status,403)
 console.log('手工录题、模板导入、组卷预览、开考与名单校验通过')
 const s=await browser.newPage()
 s.setDefaultTimeout(6000)
 s.on('pageerror',console.error)
 await s.goto(student)
 await s.getByLabel('班级').selectOption('一班')
 await s.getByLabel('学号').fill('0012')
 await s.getByLabel('姓名').fill('模拟学生')
 await s.getByText('确认进入或恢复').click()
 await s.getByText('题干0').waitFor()
 cookie='exam_session='+(await s.context().cookies()).find(c=>c.name==='exam_session').value
 const snapshot=await attempt()
 assert.equal(snapshot.items[0].points,325)
 assert.doesNotMatch(JSON.stringify(snapshot.items),/私密解析|已被修改|answer|analysis/)
 const values=['B','A,C','错','填空文本','简答内容','\t// 中文\n\n代码']
 const saved=()=>s.getByText(/已保存到教师机/).waitFor()
 async function select(i){
  await s.locator('nav button').nth(i).click()
  await s.getByText('题干'+i).waitFor()
 }
 for(let i=0;i<6;i++){
  await select(i)
  if(i<3){
   for(const letter of values[i].split(','))await s.locator('.choice').filter({hasText:letter}).click()
  }else await s.getByLabel('答案').fill(values[i])
  await saved()
 }
 await s.reload()
 await s.getByText('题干5').waitFor()
 for(let i=0;i<6;i++){
  await select(i)
  if(i<3){
   assert.equal(await s.locator('.choice[aria-pressed=true]').count(),i===1?2:1)
   await s.getByText('清空选择').click()
  }else{
   assert.equal(await s.getByLabel('答案').inputValue(),values[i])
   await s.getByLabel('答案').fill('')
  }
  await saved()
 }
 assert.ok((await attempt()).answers.every(a=>a.value===''))
 console.log('六题型作答、刷新恢复、清空、题面冻结、答案隔离通过')
 const previous=cookie
 await button(s,'切换场次').click()
 await s.getByLabel('考试场次').selectOption('0')
 await s.getByLabel('班级').fill('一班')
 await s.getByLabel('学号').fill('0099')
 await s.getByLabel('姓名').fill('模拟学生')
 await button(s,'确认进入或恢复').click()
 await s.getByText(/Q01.*偶数求和/).waitFor().catch(async e=>{console.log(await s.locator('body').innerText());throw e})
 assert.equal((await fetch(student+'/api/attempt',{headers:{cookie:previous}})).status,401)
 await button(s,'切换场次').click()
 await s.getByLabel('学号').fill('0012')
 await s.getByLabel('班级').selectOption('一班')
 await button(s,'确认进入或恢复').click()
 await s.getByText('题干5').waitFor()
 cookie='exam_session='+(await s.context().cookies()).find(c=>c.name==='exam_session').value
 assert.equal((await attempt()).attempt.id,snapshot.attempt.id)
 console.log('跨场次返回同一份答卷且原会话失效')
 }finally{await browser.close()}
}
