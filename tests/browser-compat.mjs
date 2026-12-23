import {strict as assert} from 'node:assert'
import {copyFileSync,readFileSync,writeFileSync,readdirSync,createReadStream} from 'node:fs'
import {createHash} from 'node:crypto'
import {execFileSync} from 'node:child_process'
import {join,dirname} from 'node:path'
import {chromium} from 'playwright'
import {temp,clear,student,start,binary} from './fixture.mjs'

const root=temp(), zip=join(root,'ExamBrowser.zip'), url=student+'/browser/ExamBrowser.zip'
const appStart=()=>start(root,join(root,'data'),join(root,'backup'))
const pin=readFileSync('scripts/browser.sha256','utf8').trim()
let app,browser
try{
 writeFileSync(zip,'broken')
 app=await appStart()
 assert.equal(app.info.browser_ready,false)
 assert.equal((await fetch(url)).status,503)
 await app.stop()
 copyFileSync(process.argv.includes('--offline')?join(dirname(binary),'ExamBrowser.zip'):'.tools/ExamBrowser.zip',zip)
 app=await appStart()
 assert.equal(app.info.browser_ready,true)
 const head=await fetch(url,{method:'HEAD'})
 assert.equal(head.status,200)
 const size=Number(head.headers.get('content-length'))
 assert.equal(head.headers.get('etag'),'"'+pin+'"')
 assert.equal((await fetch(url,{headers:{range:'bytes='+size+'-'}})).status,416)
 await Promise.all(Array.from({length:16},async(_,i)=>{
  const r=await fetch(url,{headers:{range:'bytes='+i+'-'+(i+1023)}})
  assert.equal(r.status,206)
  assert.equal(r.headers.get('content-range'),'bytes '+i+'-'+(i+1023)+'/'+size)
  const expected=await Array.fromAsync(createReadStream(zip,{start:i,end:i+1023}))
  assert.deepEqual(Buffer.from(await r.arrayBuffer()),Buffer.concat(expected))
 }))
 assert.equal((await fetch(student+'/browser/ExamPlate.exe')).status,404)
 browser=await chromium.launch({executablePath:process.env.CHROME_EXE})
 const page=await browser.newPage({userAgent:'Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/96.0.4664.110 Safari/537.36'})
 const external=[]
 await page.route('**/*',route=>{
  const u=new URL(route.request().url())
  if(u.origin!==student||u.pathname.startsWith('/api/')){external.push(u.href);return route.abort()}
  return u.pathname.endsWith('.js')?route.abort():route.continue()
 })
 await page.goto(student)
 await page.getByText('当前浏览器版本较旧').waitFor()
 assert.equal(await page.locator('#exam-address').inputValue(),student+'/')
 const [result]=await Promise.all([page.waitForEvent('download'),page.locator('#get-browser').click()])
 const archive=join(root,'download.zip')
 await result.saveAs(archive)
 const digest=createHash('sha256')
 for await(const part of createReadStream(archive))digest.update(part)
 assert.equal(digest.digest('hex'),pin)
 assert.deepEqual(external,[])
 const noScript=await browser.newPage({javaScriptEnabled:false})
 await noScript.goto(student)
 await noScript.locator('#get-browser').waitFor()
 const missing=await browser.newPage()
 await missing.addInitScript(()=>{window.structuredClone=undefined})
 await missing.goto(student)
 await missing.getByText('当前浏览器缺少考试所需功能').waitFor()
 assert.equal(await missing.locator('#continue').isVisible(),false)
 const partial=await browser.newPage()
 await partial.addInitScript(()=>{window.DecompressionStream=undefined})
 await partial.goto(student)
 await partial.locator('#continue').click()
 await partial.locator('.register').waitFor()
 await browser.close();browser=null
 console.log('Compatibility, fallback, 16 concurrent ranges and downloaded SHA-256 passed')
 execFileSync('pwsh.exe',['-NoProfile','-Command',
  '$ErrorActionPreference="Stop"; [IO.Compression.ZipFile]::ExtractToDirectory($env:ARCHIVE,$env:OUT)'],
  {env:{...process.env,ARCHIVE:archive,OUT:join(root,'browser')},windowsHide:true})
 const exe=join(root,'browser',readdirSync(join(root,'browser'))[0],'chrome.exe')
 browser=await chromium.launch({executablePath:exe})
 const current=await browser.newPage()
 await current.goto(student)
 await current.locator('.register').waitFor()
 await current.getByRole('link',{name:/检查浏览器兼容性/}).click()
 await current.getByText('当前浏览器通过兼容性检查').waitFor()
 console.log('Downloaded portable browser',browser.version())
 await browser.close();browser=null
 await app.stop();app=null
 execFileSync(process.execPath,['tests/mixed-judge.mjs','--self-test','--browser-only'],{env:{...process.env,CHROME_EXE:exe},stdio:'inherit',windowsHide:true})
}finally{
 await browser?.close()
 await app?.stop()
 clear(root)
}
