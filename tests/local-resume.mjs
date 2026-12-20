// Verify the shipped demo through the same no-argument workspace teachers open.
import {strict as assert} from 'node:assert'
import {copyFileSync} from 'node:fs'
import {join,resolve} from 'node:path'
import {once} from 'node:events'
import {spawn} from 'node:child_process'
import {chromium} from 'playwright'
import {binary,teacher,temp,clear,cleanJudgeEnv} from './fixture.mjs'
const offline=process.argv.includes('--offline')
const root=temp(),exe=offline?binary:join(root,'ExamJudge.exe')
let proc,browser
try{
 if(!offline)copyFileSync(binary,exe)
 proc=spawn(exe,[],{cwd:root,windowsHide:true,env:offline?cleanJudgeEnv(root):{...process.env,DEEPSEEK_API_KEY:''}})
 proc.stderr.pipe(process.stderr)
 await once(proc.stdout,'data',{signal:AbortSignal.timeout(15000)})
 browser=await chromium.launch({executablePath:process.env.CHROME_EXE})
 const page=await browser.newPage({viewport:{width:1440,height:960}})
 page.setDefaultTimeout(30000)
 page.on('dialog',d=>d.accept())
 const click=name=>page.getByRole('button',{name,exact:true}).click()
 await page.goto(teacher)
 await page.getByText('导入第一场考试').waitFor()
 await page.getByLabel('考试包文件').setInputFiles(resolve('reports/阅卷中心-20261220/本机判题演示.examzip'))
 await click('确认导入')
 await click('判题')
 await click('开始本机判题')
 await page.getByText(/本机判题 1 \/ 6/).waitFor({timeout:60000})
 await click('本份完成后停止')
 await page.getByText(/已停止 · 完成 1 份/).waitFor()
 const [{key}]=(await (await fetch(teacher+'/studio/list')).json()).rows
 const base=teacher+'/w/'+key+'/admin/api/judge'
 const id=(await (await fetch(base)).json()).versions[0][0]
 const jobs=async()=> (await (await fetch(base+'/'+id)).json()).jobs
 const before=await jobs()
 assert.equal(before.filter(j=>j.state==='排队中').length,5)
 const first=before.find(j=>j.student==='0001')
 assert.deepEqual(first.scores,[500,null])
 await page.reload()
 await click('继续阅卷')
 await click('判题')
 await click('开始本机判题')
 await page.getByText(/本轮结束 · 完成 4 份，跳过 1 份/).waitFor({timeout:120000})
 const after=await jobs()
 assert.deepEqual(after.find(j=>j.student==='0001'),first)
 assert.equal(after.length,before.length)
 assert.equal(after.find(j=>j.student==='0006').details[0].skipped,true)
 await page.getByText('本机跳过 · 待人工',{exact:true}).waitFor()
 await page.locator('tr').filter({hasText:'合成样例5'}).locator('summary').click()
 await page.evaluate(()=>window.scrollTo(0,0))
 await page.screenshot({path:'target/local/resume.png',fullPage:true})
 console.log('演示包导入、第一份后停止、重新开档继续、逐题保存、不重复计算和跳过提示通过')
}finally{
 if(browser)await browser.close()
 if(proc&&proc.exitCode===null){const end=once(proc,'exit');proc.kill();await end}
 clear(root)
}
