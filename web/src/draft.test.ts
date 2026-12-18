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
