// Test only the repository's generator output. Never execute code from imported Excel files.
import {createRequire} from 'node:module'
import {execFileSync} from 'node:child_process'
import {mkdtempSync,writeFileSync,rmSync} from 'node:fs'
import {join,resolve} from 'node:path'
import {fileURLToPath} from 'node:url'
import assert from 'node:assert/strict'
import {testRows} from '../../question-bank/solidity/contract-tests.mjs'
import * as base from '../../question-bank/solidity/questions.mjs'
import * as practice from '../../question-bank/solidity/practice.mjs'

const require=createRequire(import.meta.url), Mocha=require('mocha')
const solc=resolve('.tools/solc.exe')
const root=mkdtempSync(fileURLToPath(new URL('./.workbook-test-',import.meta.url)))
let count=0, rules=0
try{
 process.env.HARDHAT_CONFIG=join(root,'hardhat.config.cjs')
 writeFileSync(process.env.HARDHAT_CONFIG,"module.exports={solidity:'0.8.30'}")
 const {artifacts}=require('hardhat')
 const version=execFileSync(solc,['--version'],{encoding:'utf8'}).match(/Version: (0\.8\.30\+\S+)/)[1]
 for(const {rows,rub} of [base,practice]){
  for(const [id,target,,filename,ids,source] of testRows(rows,rub).slice(1)){
   const content=rows.find(r=>r[0]===id)[8],sourceName='contracts/Answer.sol'
   const input={language:'Solidity',sources:{[sourceName]:{content}},settings:{
    evmVersion:'cancun',outputSelection:{'*':{'':['ast'],'*':['abi','evm.bytecode','evm.deployedBytecode','evm.methodIdentifiers','metadata']}}
   }}
   const output=JSON.parse(execFileSync(solc,['--standard-json','--no-import-callback'],{
    input:JSON.stringify(input),timeout:15000,maxBuffer:4*1024*1024
   }))
   assert.ok(output.contracts?.[sourceName]?.[target],id)
   const info=await artifacts.saveBuildInfo('0.8.30',version,input,output)
   for(const [contractName,c] of Object.entries(output.contracts[sourceName])){
    await artifacts.saveArtifactAndDebugFile({_format:'hh-sol-artifact-1',sourceName,contractName,
     abi:c.abi,bytecode:'0x'+c.evm.bytecode.object,deployedBytecode:'0x'+c.evm.deployedBytecode.object,linkReferences:{},deployedLinkReferences:{}},info)
   }
   const file=join(root,filename)
   writeFileSync(file,source)
   const mocha=new Mocha({timeout:20000,reporter:'dot'})
   mocha.addFile(file)
   mocha.loadFiles()
   assert.deepEqual(mocha.suite.suites[0].tests.map(t=>t.title),ids.split(','))
   const failed=await new Promise(done=>mocha.run(done))
   mocha.dispose()
   assert.equal(failed,0,id)
   count++;rules+=ids.split(',').length
  }
 }
 assert.equal(count,28)
 assert.equal(rules,84)
 console.log(count,'files,',rules,'criteria passed')
}finally{
 rmSync(root,{recursive:true,force:true})
}
