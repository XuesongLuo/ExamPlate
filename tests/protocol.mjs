import {strict as assert} from 'node:assert'

export async function protocol(url,admin,db){
 const who={class_name:'测试',student_no:'0007',name:'并发登记'}
 const register=()=>fetch(url+'/api/join',{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify(who)})
 const sessions=await Promise.all([register(),register()])
 const cookies=sessions.map(r=>r.headers.get('set-cookie').split(';')[0])
 const flags=await Promise.all(sessions.map(r=>r.json()))
 assert.equal(flags.filter(r=>r.pending).length,1)
 const headers={'content-type':'application/json',cookie:cookies[flags.findIndex(r=>!r.pending)]}
 const waiting={...headers,cookie:cookies[flags.findIndex(r=>r.pending)]}
 const pending=await fetch(url+'/api/attempt',{headers:waiting})
 assert.equal(pending.status,202)
 assert.deepEqual(Object.keys(await pending.json()),['pending'])
 const read=async()=> (await fetch(url+'/api/attempt',{headers})).json()
 const first=await read()
 headers['x-session-tag']=first.session_tag
 assert.equal(first.attempt.student_no,'0007')
 assert.equal(db.prepare('SELECT count(*) n FROM attempts').get().n,1)
 const id=first.attempt.id
 assert.equal((await fetch(admin+'/admin/api/attempts/'+id+'/approve',{method:'POST'})).status,403)
 const save=b=>fetch(url+'/api/answers',{method:'PATCH',headers,body:JSON.stringify(b)})
 const b={request_id:'id1',base_revision:0,current_item_id:'Q01',changes:[{item_id:'Q01',flagged:true,value:'\n 中文\t'}]}
 assert.equal((await fetch(url+'/api/answers',{method:'PATCH',headers:waiting,body:JSON.stringify(b)})).status,401)
 assert.equal((await fetch(url+'/api/heartbeat',{method:'POST',headers})).status,200)
 assert.equal((await read()).attempt.saved_at,null)
 const ack=await (await save(b)).json()
 assert.equal(ack.revision,1)
 assert.deepEqual(await (await save(b)).json(),ack)
 b.changes[0].value=''
 assert.equal((await save(b)).status,409)
 b.request_id='id2'
 const stale=await save(b)
 assert.equal(stale.status,409)
 assert.equal((await stale.json()).revision,1)
 b.base_revision=1
 db.exec("CREATE TRIGGER fail_write BEFORE INSERT ON mutations BEGIN SELECT RAISE(ABORT,'disk full'); END")
 assert.equal((await save(b)).status,503)
 assert.equal((await read()).answers[0].value,'\n 中文\t')
 db.exec('DROP TRIGGER fail_write')
 assert.equal((await save(b)).status,200)
 assert.equal((await read()).answers[0].value,'')
 db.exec("UPDATE attempts SET heartbeat=unixepoch()-31 WHERE student_no='0007'")
 assert.equal((await (await register()).json()).pending,false)
 assert.equal((await save(b)).status,401)
 assert.equal((await fetch(url+'/api/attempt',{headers})).status,401)
 console.log('并发登记、去重与版本、故障回滚、清空、离线接管通过')
}
