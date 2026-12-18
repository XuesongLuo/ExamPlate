import {strict as assert} from 'node:assert'
import {createRequire} from 'node:module'
import {DatabaseSync} from 'node:sqlite'
import {join} from 'node:path'
import {temp,clear,start,student,teacher} from './fixture.mjs'
const {chromium}=createRequire(import.meta.url)('playwright')
const root=temp(),data=join(root,'演练'),backup=join(root,'备份')
let browser,service
try{
 service=await start(root,data,backup)
 const monitor=()=>service.admin('sample/monitor')
 assert.equal((await monitor()).autosave,5)
 const update=(url,seconds,token)=>fetch(url+'/admin/api/autosave',{method:'PUT',
  headers:{'content-type':'application/json','x-csrf-token':token},body:JSON.stringify({seconds})})
 assert.equal((await update(student,10,'')).status,404)
 assert.equal((await update(teacher,10,'')).status,403)
 assert.equal((await update(teacher,0,service.info.csrf)).status,422)
 browser=await chromium.launch({executablePath:process.env.CHROME_EXE})
 const t=await browser.newPage(),s=await browser.newPage()
 await t.goto(teacher)
 await s.goto(student)
 await s.getByLabel('班级').fill('模拟一班')
 await s.getByLabel('学号').fill('0007')
 await s.getByLabel('姓名').fill('测试学生')
 await s.getByText('确认进入或恢复').click()
 await s.getByText('自动保存约 5 秒一次').waitFor()
 const set=async n=>{
  await t.getByLabel('保存间隔').selectOption(String(n))
  await t.getByText('应用间隔').click()
  await t.getByText(/已保存，在线学生/).waitFor()
  await s.getByText('自动保存约 '+n+' 秒一次').waitFor({timeout:8000})
 }
 await set(10)
 const area=s.locator('textarea')
 let saves=0
 s.on('request',r=>{if(r.url()===student+'/api/answers')saves++})
 const saved=()=>s.waitForResponse(r=>r.url()===student+'/api/answers'&&r.ok(),{timeout:12500})
 const first=saved()
 const begin=performance.now()
 await area.fill('第一段')
 await s.waitForTimeout(5500)
 assert.equal(saves,0)
 await area.fill('第二段')
 const ack=await first
 assert.equal(ack.request().postDataJSON().changes[0].value,'第二段')
 const elapsed=performance.now()-begin
 assert.ok(elapsed>=8900&&elapsed<12000)
 console.log('10 秒档合并短暂停顿，实际耗时',Math.round(elapsed),'ms')
 await set(30)
 await area.fill('手动')
 const manual=saved()
 await s.getByText('立即保存').click()
 await manual
 await area.fill('切题')
 const change=saved()
 await s.getByRole('button',{name:/2.*未答/}).click()
 assert.equal((await change).request().postDataJSON().changes[0].value,'切题')
 const db=new DatabaseSync(join(data,'exam.db'))
 try{db.exec("UPDATE exams SET starts_at=unixepoch()-300, ends_at=unixepoch()+29 WHERE status='running'")}finally{db.close()}
 await s.getByText('自动保存约 5 秒一次').waitFor({timeout:8000})
 const last=saved()
 await area.fill('最后阶段')
 await last
 assert.equal(saves,4)
 await browser.close()
 browser=null
 await service.stop()
 service=await start(root,data,backup)
 assert.equal((await monitor()).autosave,30)
 console.log('权限、范围、心跳更新、立即保存、切题、临近截止加速和重启保留通过')
}finally{
 if(browser)await browser.close()
 if(service)await service.stop()
 clear(root)
}
