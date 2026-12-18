import { randomId } from './api'
export type Answer={item_id:string,value:string,flagged:boolean}
export type Sheet={current_item_id:string,answers:Answer[]}
export type Batch={submit?:boolean,request_id:string,base_revision:number,current_item_id:string,changes:Answer[]}
export type Draft={revision:number,base:Sheet,local:Sheet,batch?:Batch}
export function changes(base:Sheet,local:Sheet){
  return local.answers.filter((a,i)=>a.value!==base.answers[i].value || a.flagged!==base.answers[i].flagged)
}
export function prepare(d:Draft){
  if(d.batch) return d.batch
  // Bound the encoded request even if many large answers were edited offline.
  const diff=changes(d.base,d.local).slice(0,5)
  if(!diff.length && d.base.current_item_id===d.local.current_item_id) return
  d.batch={request_id:randomId(),base_revision:d.revision,current_item_id:d.local.current_item_id,changes:diff.map(a=>({...a}))}
  return d.batch
}
export function acknowledge(d:Draft,b:Batch,revision:number){
  d.base={current_item_id:b.current_item_id,answers:d.base.answers.map(a=>b.changes.find(c=>a.item_id===c.item_id)??a)}
  d.revision=revision
  delete d.batch
}

let db:Promise<IDBDatabase>|undefined
function open(){
  return db??=new Promise((resolve,reject)=>{
    const req=indexedDB.open('examplate',1)
    req.onupgradeneeded=()=>req.result.createObjectStore('drafts')
    req.onerror=()=>reject(req.error)
    req.onsuccess=()=>resolve(req.result)
  })
}
export async function cache(key:string,draft?:Draft|null):Promise<Draft|undefined>{
  const copy=draft?JSON.stringify(draft):null
  const conn=await open()
  return new Promise((resolve,reject)=>{
    const tx=conn.transaction('drafts',draft===undefined?'readonly':'readwrite')
    const store=tx.objectStore('drafts')
    const req=draft===undefined?store.get(key):copy?store.put(copy,key):store.delete(key)
    tx.onabort=()=>reject(tx.error)
    tx.oncomplete=()=>resolve(draft===undefined&&req.result?JSON.parse(req.result):undefined)
  })
}
