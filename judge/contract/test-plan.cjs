// Cross-check the versioned Windows plan interpreter against Hardhat Network.
// Only trusted repository fixtures are compiled. No uploaded scripts or sources.
'use strict'
const assert=require('node:assert/strict')
const {readFileSync}=require('node:fs')
const {execFileSync}=require('node:child_process')
const {resolve}=require('node:path')
const {executePlan,validateReceipt}=require('../../src/backup/studio/engine/chain.cjs')
const solc=resolve(__dirname,'../../.tools/solc.exe')
process.chdir(__dirname)
const provider=require('hardhat').network.provider
const rpc=(method,...params)=>provider.request({method,params})
async function transaction(from,to,data,label,revert=false){
 const request={from,to,data,gas:'0x3d0900'}
 let hash
 try{
  hash=await rpc('eth_sendTransaction',request)
 }catch(error){
  // Hardhat throws for a mined, reverted transaction. Verify its receipt too.
  if(!error.transactionHash&&!error.data?.transactionHash)throw error
  hash=error.transactionHash??error.data.transactionHash
 }
 const receipt=await rpc('eth_getTransactionReceipt',hash)
 validateReceipt(hash,receipt)
 if(receipt.status==='0x0'){
  const trace=await rpc('debug_traceTransaction',hash,{disableMemory:true,disableStack:true,disableStorage:true})
  if(!trace.failed||trace.structLogs.at(-1)?.op!=='REVERT')throw Error('unconfirmed revert')
 }
 assert.equal(receipt.status,revert?'0x0':'0x1',label)
 return receipt
}
async function check(source,target='Box'){
 const {tests}=require('./'+target+'.tests.json')
 const {bin,hashes}=JSON.parse(execFileSync(solc,['--combined-json','bin,hashes','-'],
  {input:source,timeout:15000,stdio:'pipe'})).contracts['<stdin>:'+target]
 const scores=[]
 for(const test of tests){
  await rpc('hardhat_reset')
  const [owner,sender]=await rpc('eth_accounts')
  const {contractAddress:address}=await transaction(owner,undefined,'0x'+bin,'部署')
  try{
   await executePlan(test,{address,methods:hashes,sender,rpc,tx:transaction})
   scores.push(Math.round(test.points*100))
  }catch(e){
   if(!(e instanceof assert.AssertionError))throw e
   scores.push(0)
  }
 }
 return scores
}
async function main(){
 const box=readFileSync('Box.sol','utf8')
 assert.deepEqual(await check(box),[100,150,100,150])
 assert.deepEqual(await check(box.replace('require(next <= 100, "limit");','')),[100,150,100,0])
 assert.deepEqual(await check(box.replace('emit Updated(msg.sender, next);','')),[100,150,0,150])
 console.log('Hardhat · 完整实现 5 分，缺少上限检查 3.5 分，缺少事件 4 分')
 const counter=readFileSync('Counter.sol','utf8')
 assert.deepEqual(await check(counter,'Counter'),[500,500,500,500])
 assert.deepEqual(await check(counter.replace('++count;', 'count += 1;'),'Counter'),[500,500,500,500])
 assert.deepEqual(await check(counter.replace('count = 0;',''),'Counter'),[500,500,500,0])
 console.log('Hardhat · 两种计数器实现均得 20 分，重置失效得 15 分')
}
main().catch(e=>{console.error(e);process.exitCode=1})
