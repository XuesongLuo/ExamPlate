import {it,expect} from 'vitest'
import {prepare,acknowledge,type Draft} from './draft'

it('响应延迟期间继续编辑，重试不变，清空与切题仍然发送',()=>{
 const base={current_item_id:'Q01',answers:[{item_id:'Q01',value:'原文',flagged:false}]}
 const d:Draft={revision:2,base,local:structuredClone(base)}
 d.local.answers[0].value='  中文\n\n'
 const first=prepare(d)!
 d.local.answers[0].value=''
 d.local.current_item_id='Q02'
 expect(prepare(d)).toEqual(first)
 expect(first.changes[0].value).toBe('  中文\n\n')
 acknowledge(d,first,3)
 const second=prepare(d)!
 expect(second.changes[0].value).toBe('')
 expect(second.current_item_id).toBe('Q02')
 expect(second.base_revision).toBe(3)
 acknowledge(d,second,4)
 expect(prepare(d)).toBeUndefined()
})

import {planSave,type Code} from './coding'

it('按 UTF-8 字节隔离超限答案，保留合法题和原草稿',()=>{
 const items=[{id:'Q01',coding:{mode:'程序补全'} as Code},{id:'Q02'}]
 const rows=[{item_id:'Q01',flagged:false,value:JSON.stringify({blank_1:'中'.repeat(87381)+'ab'})},
  {item_id:'Q02',flagged:false,value:'正常答案'}]
 const plan=planSave(rows,items,rows)
 expect(plan.issues[0].message).toContain('blank_1')
 expect(plan.eligible).toEqual([rows[1]])
 rows[0].value=JSON.stringify({blank_1:'中'.repeat(87381)+'a'})
 expect(planSave(rows,items,rows).eligible).toHaveLength(2)
})

it('大项目按文件分批，确认首批后仍能发送剩余文件',()=>{
 const files=Array.from({length:33},(_,i)=>({file_id:'f'+i,source:'x'.repeat(262144)}))
 const items=[{id:'Q01',coding:{mode:'多文件项目'} as Code}]
 const local=[{item_id:'Q01',value:JSON.stringify({files}),flagged:false}]
 const base=[{...local[0],value:'{"files":[]}'}]
 const first=planSave(local,items,base).eligible
 expect(JSON.parse(first[0].value).files).toHaveLength(31)
 expect(planSave(local,items,first).eligible).toEqual(local)
})
