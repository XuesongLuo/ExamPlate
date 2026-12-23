import assert from 'node:assert/strict'
import {validateReceipt} from '../src/backup/studio/engine/chain.cjs'

// Malformed provider replies must never become assertion failures (deductions).
const hash='0x'+'ab'.repeat(32)
const log={address:'0x'+'12'.repeat(20),topics:[hash],data:'0x00'}
const success={transactionHash:hash,status:'0x1',logs:[log]}
validateReceipt(hash,success)
validateReceipt(hash,{...success,status:'0x0',logs:[]})
for(const receipt of [
 null, {...success,transactionHash:'0x'+'cd'.repeat(32)},
 {...success,status:'0x2'}, {...success,logs:null}, {...success,status:'0x0'},
 ...[{address:'0x12'},{topics:['0x00']},{data:'0x1'}].map(bad=>({...success,logs:[{...log,...bad}]}))
]){
 assert.throws(()=>validateReceipt(hash,receipt),e=>e.constructor===Error && /invalid|inconsistent/.test(e.message))
}
console.log('内存链回执正常、回滚及 8 种故障检查通过')
