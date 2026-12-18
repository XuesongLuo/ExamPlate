// Only locked dependencies, in-memory Solidity sources and fixed test groups.
const solc=require('solc')
const hre=require('hardhat')
const {BrowserProvider,ContractFactory}=require('ethers')
const assert=require('node:assert/strict')
const checks=['deploy','register','task','permission','redeem','event']
const location={deploy:'StudentManager',register:'StudentManager',task:'TaskManager',permission:'StudentManager',redeem:'RewardManager',event:'RewardManager'}

function compile({files,source}) {
 const sources=Object.create(null)
 for(const f of files){
  if(!/^contracts\/(?:[\w-]+\/)*[\w-]+\.sol$/.test(f.path)||sources[f.path])throw Error('模板路径错误')
  const content=f.editable?source[f.path]:f.source
  if(typeof content!=='string')throw Error('项目文件不完整')
  sources[f.path]={content}
 }
 if(Object.keys(source).length!==files.filter(f=>f.editable).length)throw Error('编辑区与模板不符')
 const input={language:'Solidity',sources,settings:{outputSelection:{'*':{'*':['abi','evm.bytecode.object']}}}}
 const output=JSON.parse(solc.compile(JSON.stringify(input)))
 const e=output.errors?.find(e=>e.severity==='error')
 if(e)return {error:{status:'compile',detail:String(e.sourceLocation?.file||'Solidity').slice(0,100)+' @'+(e.sourceLocation?.start??0)}}
 return output.contracts
}

async function exercise(contracts,group) {
 await hre.network.provider.request({method:'hardhat_reset',params:[]})
 const provider=new BrowserProvider(hre.network.provider,undefined,{cacheTimeout:-1})
 const [owner,learner,other]=await Promise.all([0,1,2].map(i=>provider.getSigner(i)))
 const user=await learner.getAddress()
 const deploy=async(name,...args)=>{
  const c=contracts['contracts/'+name+'.sol']?.[name]
  assert.ok(c?.evm.bytecode.object)
  const instance=await new ContractFactory(c.abi,'0x'+c.evm.bytecode.object,owner).deploy(...args)
  await instance.waitForDeployment()
  return instance
 }
 const send=async tx=>(await tx).wait()
 const reject=async fn=>{
  try{await send(fn())}catch(e){
   if(e.code==='CALL_EXCEPTION'||/revert/i.test(e.message))return
   throw e
  }
  assert.fail('交易应回滚')
 }
 const students=await deploy('StudentManager')
 const tasks=await deploy('TaskManager',students.target)
 const rewards=await deploy('RewardManager',students.target)
 if(group==='deploy')return
 for(const method of ['configure','register','points','deduct'])assert.equal(typeof students[method],'function')
 await send(students.configure(tasks.target,rewards.target))
 await send(students.connect(learner).register())
 const balance=()=>students.points(user)
 assert.equal(await balance(),0n)
 if(group==='register'){
  await reject(()=>students.connect(learner).register())
  return
 }
 assert.equal(typeof tasks.claim,'function')
 await send(tasks.connect(learner).claim())
 assert.equal(await balance(),10n)
 if(group==='task'){
  await reject(()=>tasks.connect(learner).claim())
  assert.equal(await balance(),10n)
  return
 }
 if(group==='permission'){
  await reject(()=>students.connect(other).deduct(user,1))
  await reject(()=>students.connect(other).configure(other.address,other.address))
  assert.equal(await balance(),10n)
 }
 assert.equal(typeof rewards.redeem,'function')
 const receipt=await send(rewards.connect(learner).redeem(1))
 assert.equal(await balance(),3n)
 if(group==='event'){
  const event=receipt.logs.find(l=>l.address.toLowerCase()===rewards.target.toLowerCase()&&l.fragment?.name==='Redeemed')
  assert.deepEqual(Array.from(event?.args||[]),[user,1n,7n])
 }
 if(group==='redeem'){
  assert.equal(typeof rewards.stock,'function')
  assert.equal(await rewards.stock(),1n)
  await reject(()=>rewards.connect(learner).redeem(1))
  assert.equal(await rewards.stock(),1n)
  assert.equal(await balance(),3n)
 }
}
async function check(task){
 try{
  if(!checks.includes(task.input)||!solc.version().startsWith('0.8.20+'))throw Error('未知测试组或编译器')
  const contracts=compile(task)
  if(contracts.error)return contracts.error
  try{
   await exercise(contracts,task.input)
   return {status:'ok',output:'PASS'}
  }catch(e){
   if(['ERR_ASSERTION','CALL_EXCEPTION','BAD_DATA','UNSUPPORTED_OPERATION','INVALID_ARGUMENT'].includes(e.code)||/VM Exception while processing transaction/.test(e.message)){
    return {status:'ok',output:'FAIL',detail:'contracts/'+location[task.input]+'.sol · '+task.input}
   }
   throw e
  }
 }catch{return {status:'system',detail:'检查本地编译器、模板和测试组'}}
}
module.exports={check,checks}
if(require.main===module){
 const task=JSON.parse(require('node:fs').readFileSync(0,'utf8'))
 check(task).then(result=>process.stdout.write(JSON.stringify(result)))
}
