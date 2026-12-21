import { strict as assert } from 'node:assert'
import { spawn, execFileSync } from 'node:child_process'
import { setTimeout as wait } from 'node:timers/promises'
import { once } from 'node:events'
import {temp,clear} from './fixture.mjs'
import { join } from 'node:path'
import { DatabaseSync, backup } from 'node:sqlite'

const original = temp()
let dir=original
const admin = 'http://127.0.0.1:8080'
const student = 'http://127.0.0.1:8081'
async function restoreSnapshot(binary,info){
  const url=admin+'/admin/api/backups'
  for(let i=0;i<40;i++){
    const res=await fetch(url,{method:'POST',headers:{'x-csrf-token':info.csrf}})
    const result=await res.json()
    if(res.status===503&&result.message.includes('已有备份任务')){
      await wait(150)
      continue
    }
    assert.equal(res.status,200,result.message)
    assert.ok(result.counts.grades===0&&result.counts.receipts>0)
    const source=join(original,'backups',result.file.slice(0,-3))
    const target=join(original,'还原演练')
    execFileSync(binary,['--restore',source,target],{windowsHide:true,timeout:15000})
    return target
  }
  assert.fail('未能启动手动备份')
}
async function run(round) {
  const binary=round===0 && process.env.EXAMPLATE_PREVIOUS || process.env.EXAMPLATE_BINARY || 'target/debug/examplate.exe'
  const child = spawn(binary, [dir], {windowsHide:true})
  const exited = once(child, 'exit')
  child.stderr.pipe(process.stderr)
  try {
    await Promise.race([
      once(child.stdout, 'data', {signal:AbortSignal.timeout(10000)}),
      exited.then(() => { throw Error('启动失败') })
    ])
    for (const [base,role] of [[admin,'teacher'],[student,'student']]) {
      const html = await (await fetch(base)).text()
      assert.ok(html.includes('data-role="' + role + '"'))
      const assets = [...html.matchAll(/"(\/assets\/[^"]+)"/g)]
      assert.ok(assets.length >= 2)
      for (const [,path] of assets) assert.ok((await (await fetch(base+path)).text()).length)
    }
    const info = await (await fetch(admin+'/admin/api/status')).json()
    assert.equal(info.data_dir,dir)
    assert.equal((await fetch(student+'/admin/api/status')).status,404)
    assert.equal((await fetch(admin+'/admin/api/status',{headers:{Origin:student}})).status,403)
    const db = new DatabaseSync(join(dir,'exam.db'))
    try {
      if(process.argv.includes('--draw')){
        const { draw }=await import('./draw.mjs')
        await draw({admin,student,db,round,info})
      }
      if(process.argv.includes('--recovery')) {
        const { check } = await import('./recovery.mjs')
        await check({admin,student,db,round})
      }
      if(process.argv.includes('--publishing')){
        const { publishing }=await import('./publishing.mjs')
        await publishing({admin,student,db,round,info})
      }
      if(process.argv.includes('--marking')){
        const { marking }=await import('./marking.mjs')
        await marking({admin,student,db,round,info})
      }
      if (!round) db.exec("INSERT INTO exams(title) VALUES ('模拟考试')")
      assert.equal(db.prepare("SELECT title FROM exams WHERE sample=0 AND status='draft'").get().title,'模拟考试')
      assert.equal(db.prepare('PRAGMA integrity_check').get().integrity_check,'ok')
    } finally { db.close() }
    if(!round&&process.argv.includes('--marking')&&!process.env.EXAMPLATE_PREVIOUS){
      dir=await restoreSnapshot(binary,info)
    }
    console.log('通过第',round+1,'次启动检查')
  } finally {
    if (child.exitCode === null) child.kill()
    await exited
  }
  if(round)for(const name of ['draw','marking']){
    if(process.argv.includes('--'+name)){
      const suite=await import('./'+name+'.mjs')
      await suite.judge(binary,admin)
    }
  }
}

try {
  await run(0)
  if(process.argv.includes('--marking')){
    // Older builds have no snapshot API. Only the upgrade case uses Node's backup.
    if(process.env.EXAMPLATE_PREVIOUS){
      const old=new DatabaseSync(join(original,'exam.db'))
      dir=temp()
      try{await backup(old,join(dir,'exam.db'))}finally{old.close()}
    }
    const restored=new DatabaseSync(join(dir,'exam.db'))
    try{
      restored.exec("UPDATE exams SET starts_at=unixepoch()-300,ends_at=unixepoch()-1 WHERE title='综合编程' AND status='running'")
    }finally{restored.close()}
  }
  await run(1)
} finally {
  if(dir!==original&&process.env.EXAMPLATE_PREVIOUS)clear(dir)
  clear(original)
}
