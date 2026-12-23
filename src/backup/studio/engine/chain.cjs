// A single invocation owns one in-memory provider and one fixed assertion group.
// No socket, fork, wallet, user script, filesystem cache or shared chain.
'use strict'
const assert=require('node:assert/strict')
const hash32=s=>typeof s==='string'&&/^0x[0-9a-f]{64}$/i.test(s)
// Provider failures must exit nonzero. Only verified contract behavior can fail a rubric.
function validateReceipt(hash,r){
 if(!hash32(hash)||r?.transactionHash!==hash||!['0x0','0x1'].includes(r.status)||!Array.isArray(r.logs))
  throw Error('invalid receipt')
 for(const l of r.logs){
  if(!/^0x[0-9a-f]{40}$/i.test(l?.address)||!Array.isArray(l.topics)||!l.topics.every(hash32)||
     typeof l.data!=='string'||!/^0x([0-9a-f]{2})*$/i.test(l.data))throw Error('invalid log')
 }
 if(r.status==='0x0'&&r.logs.length)throw Error('inconsistent revert receipt')
}
const word=n=>BigInt(n).toString(16).padStart(64,'0')
const accounts=[101,102,103].map(n=>'0x'+word(n).slice(-40))
const [owner,student,other]=accounts
const selectors={
 configure:'e470d5cf',register:'1aa3a008',points:'358b8166',registered:'b2dd5c07',
 deduct:'47055321',claim:'4e71d92d',redeem:'db006a75',stock:'bdf3c4ae'
}
const events={
 Redeemed:'0xf3a670cd3af7d64b488926880889d08a8585a138ff455227af6737339a1ec262'
}
function encode(name,args){
 if(!Object.hasOwn(selectors,name))throw Error('unknown method')
 return '0x'+selectors[name]+args.map(word).join('')
}
// A frozen v1 "storage" case is one all-or-nothing test, even in a newer archive.
const legacyStorage={name:'Box.sol · 写入、事件通过，回滚后仍为 7',steps:[
 {op:'send',method:'set(uint256)',args:[7]},
 {op:'event',method:'Updated(address,uint256)',args:['$sender',7]},
 {op:'read',method:'value()',equals:7},
 {op:'revert',method:'set(uint256)',args:[101]},
 {op:'read',method:'value()',equals:7}
]}
async function executePlan(plan,{address,methods,sender,rpc,tx}){
 let receipt
 for(const [i,{op,method,args=[],equals}] of plan.steps.entries()){
  const label=plan.name+' · 第'+(i+1)+'步 '+method
  const encoded=args.map(v=>word(v==='$sender'?sender:v)).join('')
  if(op==='event'){
   const topic=await rpc('web3_sha3','0x'+Buffer.from(method).toString('hex'))
   if(!hash32(topic)||!receipt)throw Error('invalid event context')
   const logs=receipt.logs.filter(l=>l.address===address&&l.topics.length===1&&l.topics[0]===topic)
   assert.equal(logs.length,1,label+' 事件数量错误')
   assert.equal(logs[0].data,'0x'+encoded,label+' 事件参数不匹配')
   receipt=undefined
   continue
  }
  if(!Object.hasOwn(methods,method))assert.fail(label+' 接口不存在')
  const data='0x'+methods[method]+encoded
  if(op==='read'){
   const value=await rpc('eth_call',{from:sender,to:address,data,gas:'0x100000'},'latest')
   if(!hash32(value))throw Error('invalid return')
   assert.equal(BigInt(value),BigInt(equals),label+' 预期 '+equals+'，实际 '+BigInt(value))
   receipt=undefined
  }else if(op==='send'||op==='revert'){
   receipt=await tx(sender,address,data,label,op==='revert')
  }else throw Error('unknown test operation')
 }
 return plan.name+' · '+plan.steps.length+' 步通过'
}
async function run({group,code,target,methods}){
 const {Provider,EdrContext,SpecId,MineOrdering}=require('./tools/edr.node')
 const p=await Provider.withConfig(new EdrContext(),{
  allowBlocksWithSameTimestamp:false,allowUnlimitedContractSize:false,
  bailOnCallFailure:true,bailOnTransactionFailure:false,blockGasLimit:10000000n,
  chainId:31337n,networkId:31337n,chains:[],coinbase:Buffer.alloc(20),enableRip7212:false,
  hardfork:SpecId.Cancun,genesisAccounts:[],initialDate:1700000000n,minGasPrice:0n,
  mining:{autoMine:true,memPool:{order:MineOrdering.Fifo}}
 },{enable:false,decodeConsoleLogInputsCallback:()=>[],printLineCallback:()=>{}},{},()=>{})
 let id=0,count=0
 async function rpc(method,...params){
  if(++id>100)throw Error('request limit')
  const response=await p.handleRequest(JSON.stringify({jsonrpc:'2.0',id,method,params}))
  const result=typeof response.data==='string'?JSON.parse(response.data):response.data
  if(result.error||result.result==null)throw Error(method+': '+JSON.stringify(result.error))
  return result.result
 }
 if(await rpc('eth_blockNumber')!=='0x0')throw Error('dirty chain')
 for(const a of accounts){
  await rpc('hardhat_impersonateAccount',a)
  await rpc('hardhat_setBalance',a,'0x1000000000000000000')
 }
 async function tx(from,to,data,label,revert=false){
  if(++count>16)throw Error('transaction limit')
  const hash=await rpc('eth_sendTransaction',{from,to,data,gas:'0x3d0900'})
  const receipt=await rpc('eth_getTransactionReceipt',hash)
  validateReceipt(hash,receipt)
  if(receipt.status==='0x0'){
   const trace=await rpc('debug_traceTransaction',hash,{disableMemory:true,disableStack:true,disableStorage:true})
   if(trace.pass!==false||trace.structLogs?.at(-1)?.opName!=='REVERT')throw Error('unconfirmed revert')
  }
  assert.equal(receipt.status,revert?'0x0':'0x1',label+(revert?' 应回滚却成功':' 调用意外回滚'))
  return receipt
 }
 const contracts=new Map()
 async function deploy(name,...args){
  if(!/^[0-9a-f]+$/i.test(code[name]||''))throw Error('missing bytecode')
  const r=await tx(owner,undefined,'0x'+code[name]+args.map(word).join(''),name+'.sol 部署')
  const address=r.contractAddress
  if(!address||await rpc('eth_getCode',address,'latest')==='0x')throw Error('no deployed code')
  contracts.set(address,name)
  return address
 }
 const label=(to,name,from)=>contracts.get(to)+'.sol · '+name+' · '+(from===owner?'教师':from===student?'学生':'未授权账户')
 const send=(from,to,name,args=[],revert=false)=>tx(from,to,encode(name,args),label(to,name,from),revert)
 async function check(to,name,expected,...args){
  const value=await rpc('eth_call',{from:student,to,data:encode(name,args),gas:'0x100000'},'latest')
  if(!/^0x[0-9a-f]{64}$/i.test(value))throw Error('invalid return')
  assert.equal(BigInt(value),BigInt(expected),label(to,name,student)+' 预期 '+expected+'，实际 '+BigInt(value))
 }
 function event(r,to,name,...args){
  const matches=r.logs.filter(l=>l.address===to&&l.topics.length===1&&l.topics[0]===events[name])
  assert.equal(matches.length,1,contracts.get(to)+'.sol · '+name+' 事件数量错误')
  assert.equal(matches[0].data,'0x'+args.map(word).join(''),name+' 事件参数不匹配')
 }
 if(methods){
  const plan=group==='storage'?legacyStorage:JSON.parse(group)
  return executePlan(plan,{address:await deploy(target),methods,sender:student,rpc,tx})
 }
 const s=await deploy('StudentManager')
 const t=await deploy('TaskManager',s)
 const r=await deploy('RewardManager',s)
 for(const address of [t,r]){
  const slot=await rpc('eth_getStorageAt',address,'0x0','latest')
  if(!hash32(slot))throw Error('invalid storage word')
  assert.equal(BigInt(slot),BigInt(s),contracts.get(address)+'.sol 构造器关联失败')
 }
 if(group==='deploy')return '三个合约部署成功，学生合约地址关联正确'
 await send(owner,s,'configure',[t,r])
 await send(student,s,'register')
 const balance=n=>check(s,'points',n,student)
 await check(s,'registered',1,student)
 await balance(0)
 if(group==='register'){
  await send(student,s,'register',[],true)
  await check(s,'registered',1,student)
  await balance(0)
  return '重复注册已回滚，注册状态保留，积分为 0'
 }
 await send(student,t,'claim')
 await balance(10)
 if(group==='task'){
  await send(student,t,'claim',[],true)
  await balance(10)
  return '重复领取已回滚，积分保持 10'
 }
 if(group==='permission'){
  await send(other,s,'deduct',[student,1],true)
  await balance(10)
  await send(other,s,'configure',[other,other],true)
  await balance(10)
 }
 await check(r,'stock',2)
 const receipt=await send(student,r,'redeem',[1])
 await balance(3)
 await check(r,'stock',1)
 if(group==='permission')return '未授权扣分和配置均回滚，授权扣分成功'
 if(group==='event'){
  event(receipt,r,'Redeemed',student,1,7)
  return 'Redeemed 学生地址、商品 1 和价格 7 匹配'
 }
 if(group!=='redeem')throw Error('unknown group')
 await send(student,r,'redeem',[1],true)
 await check(r,'stock',1)
 await balance(3)
 return '余额不足已回滚，积分保持 3，库存保持 1'
}
module.exports={validateReceipt,executePlan}
if(require.main===module){
const input=JSON.parse(require('node:fs').readFileSync(0,'utf8'))
run(input).then(detail=>({ok:true,detail}),error=>{
 if(error instanceof assert.AssertionError)return {ok:false,detail:error.message}
 throw error
}).then(result=>process.stdout.write(JSON.stringify(result),()=>process.exit(0)))
 .catch(error=>{console.error(error.message);process.exit(1)})
}
