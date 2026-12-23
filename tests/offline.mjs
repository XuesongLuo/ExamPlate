// Test the final ZIP, with no developer paths or tool selection in the judge process.
import {strict as assert} from 'node:assert'
import {execFileSync,spawn} from 'node:child_process'
import {once} from 'node:events'
import {appendFileSync,existsSync,readFileSync,renameSync} from 'node:fs'
import {createHash} from 'node:crypto'
import {join,resolve} from 'node:path'
import {teacher,temp,clear,cleanJudgeEnv} from './fixture.mjs'

const name='ExamJudge-Offline-Windows-x64',root=temp(),dir=join(root,name)
const exe=join(dir,'ExamJudge.exe'),tools=join(dir,'Toolchains')
let proc,csrf
const start=async(extra={})=>{
 proc=spawn(exe,[],{cwd:root,windowsHide:true,env:{...cleanJudgeEnv(root),...extra}})
 proc.stderr.pipe(process.stderr)
 await Promise.race([once(proc.stdout,'data',{signal:AbortSignal.timeout(15000)}),once(proc,'exit').then(()=>{throw Error('启动失败')})])
 csrf=(await (await fetch(teacher+'/admin/api/status')).json()).csrf
}
const stop=async()=>{
 if(proc&&proc.exitCode===null){const end=once(proc,'exit');proc.kill();await end}
}
const post=async path=>(await fetch(teacher+'/studio/'+path,{method:'POST',headers:{'x-csrf-token':csrf}})).json()
try{
 execFileSync('pwsh.exe',['-NoProfile','-Command',
  '$ErrorActionPreference="Stop"; [IO.Compression.ZipFile]::ExtractToDirectory($env:TEST_ZIP,$env:TEST_ROOT)'],
  {env:{...process.env,TEST_ZIP:resolve(process.env.EXAMJUDGE_OFFLINE_ZIP||join('release',name+'.zip')),TEST_ROOT:root},windowsHide:true})
 assert.ok(readFileSync(exe).equals(readFileSync(join(dir,'ExamPlate.exe'))))
 assert.ok(!existsSync(join(dir,'ExamJudgeData')))
 const sums=readFileSync(join(dir,'SHA256SUMS.txt'),'utf8').trim().split(/\r?\n/)
 for(const line of sums){
  const file=line.slice(66)
  assert.ok(!/(?:ExamJudgeData|\.db$|\.sqlite|\.examzip|\.env$|node_modules|\.log$)/i.test(file),file)
  assert.equal(createHash('sha256').update(readFileSync(join(dir,file))).digest('hex').toUpperCase(),line.slice(0,64),file)
 }
 console.log('解压校验通过',sums.length)
 execFileSync(process.execPath,['tests/browser-compat.mjs','--offline'],{stdio:'inherit',env:{...process.env,EXAMPLATE_BINARY:exe}})
 await start()
 const scan=await post('tools')
 assert.ok(scan.portable)
 assert.equal(scan.tools.length,7)
 for(const {result} of scan.tools){
  assert.equal(result.state,'已检测',JSON.stringify(result))
  assert.ok(result.path.startsWith(tools))
 }
 for(const id of ['isolation','python','java','c','cpp','solidity','chain']){
  const r=await post('selftest/'+id)
  assert.ok(r.passed,JSON.stringify(r).slice(0,1500))
  console.log(id,r.status)
 }
 await stop()
 for(const test of ['local-resume','local','contracts']){
  execFileSync(process.execPath,['tests/'+test+'.mjs','--offline'],{stdio:'inherit',env:{...process.env,EXAMPLATE_BINARY:exe}})
 }
 execFileSync(process.execPath,['tests/mixed-judge.mjs','--offline','--self-test'],{stdio:'inherit',env:{...process.env,EXAMPLATE_BINARY:exe}})
 await start({EXAMJUDGE_TOOLS:join(root,'should-be-ignored')})
 assert.ok((await post('selftest/python')).passed)
 for(const [kind,file] of [['chain','edr.node'],['solc','solc.exe']]){
  const path=join(tools,kind,file)
  renameSync(path,path+'.missing')
  const failed=await post('selftest/chain')
  assert.match(failed.message,/完整性核验失败|缺少程序/)
  assert.ok(!existsSync(join(dir,'ExamJudgeData','solidity-work-v1')))
  renameSync(path+'.missing',path)
 }
 console.log('缺少 EDR、solc 阻断执行且临时文件清理通过')
 const manifest=join(tools,'java','manifest.json')
 appendFileSync(manifest,' ')
 assert.match((await post('selftest/java')).message,/清单与程序不匹配/)
 appendFileSync(join(tools,'msvc','cl.exe'),'changed')
 assert.match((await post('selftest/c')).message,/完整性核验失败/)
 assert.ok((await post('selftest/python')).passed)
 await stop()
 renameSync(tools,join(root,'Toolchains'))
 await start({PATH:join(root,'Toolchains','python')+';'+cleanJudgeEnv(root).PATH})
 assert.match((await post('selftest/python')).message,/缺少 python/)
 assert.equal((await fetch(teacher+'/studio/list')).status,200)
 console.log('工具清单替换、文件修改、整包缺失和禁止 PATH 回退通过')
}finally{
 await stop()
 clear(root)
}
