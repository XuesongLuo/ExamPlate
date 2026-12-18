// Only repository-owned fixtures here. Never load a task packet in this test.
const {check,checks}=require('./check.cjs')
const assert=require('node:assert/strict')
const reference=require('./reference.json')
const path='contracts/StudentManager.sol'
const incomplete={...reference,[path]:reference[path].replace('require(msg.sender==reward);','')}
const files=[
 {path:'contracts/OwnableSimple.sol',editable:false,source:'pragma solidity ^0.8.20; contract OwnableSimple {address public owner=msg.sender; modifier onlyOwner(){require(msg.sender==owner);_;}}'},
 {path:'contracts/IStudentManager.sol',editable:false,source:'pragma solidity ^0.8.20; interface IStudentManager {function points(address student) external view returns(uint256);function deduct(address student,uint256 amount) external;}'},
 ...Object.keys(reference).map(path=>({path,editable:true}))
]
async function test(){
 for(const source of [reference,incomplete,incomplete,reference]){
  let total=0
  for(const [i,input] of checks.entries()){
   const result=await check({files,source,input})
   assert.equal(result.status,'ok',JSON.stringify(result))
   if(result.output==='PASS')total+=[2,3,3,4,4,2][i]
   else assert.equal(input,'permission')
  }
  console.log(source===reference?'reference':'missing permission',total)
  assert.equal(total,source===reference?18:14)
 }
 assert.equal((await check({files,source:{...reference,[path]:'invalid'},input:'deploy'})).status,'compile')
 assert.equal((await check({files,source:reference,input:'unknown'})).status,'system')
}
test().catch(e=>{console.error(e);process.exitCode=1})
