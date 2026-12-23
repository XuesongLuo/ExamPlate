import {Workbook,SpreadsheetFile,FileBlob} from '@oai/artifact-tool'

import assert from 'node:assert/strict'
import {execFileSync} from 'node:child_process'
import {testRows} from './contract-tests.mjs'
import {writeFile} from 'node:fs/promises'
const practice=process.argv.includes('--practice')
const {rows,rub,sources}=await import(practice?'./practice.mjs':'./questions.mjs')
const w=Workbook.create()
assert.equal(rows.length,41)
const codes=practice?sources.map(s=>s.code):rows.slice(-4).flatMap(r=>[r[8],r[14]])
for(const input of codes){
 execFileSync('.tools/solc.exe',['--bin','-'],{input,stdio:['pipe','pipe','pipe']})
}
const sheets=[['试题',rows,[115,97,80,370,170,170,170,170,480,80,350,110,100,110,480,210,240,270]],['评分项',rub,[115,130,140,80,390,90]]]
sheets.push(['合约测试',testRows(rows,rub),[120,115,114,182,146,1280]])
if(practice){
 sheets[0][2][3]=510
 sheets[0][2][15]=260
 sheets[0][2][16]=260
}
for(const [name,data,widths] of sheets){
 const s=w.worksheets.add(name),a=s.getRangeByIndexes(0,0,data.length,widths.length)
 a.values=data
 const table=s.tables.add(a,true,({试题:'Questions',评分项:'Rubric',合约测试:'ContractTests'})[name])
 table.style='TableStyleLight1'
 table.showFilterButton=true
 a.format={font:{name:'Helvetica Neue',size:10,color:'#183853'},wrapText:true,verticalAlignment:'center',rowHeight:48}
 widths.forEach((v,i)=>a.getColumn(i).format.columnWidthPx=v)
 a.getRow(0).format={fill:'#CEE8EF',font:{name:'Helvetica Neue',size:10,bold:true,color:'#103B50'},rowHeight:28,horizontalAlignment:'center'}
 if(name==='合约测试'){
  const body=s.getRangeByIndexes(1,0,data.length-1,widths.length)
  body.format.verticalAlignment='top'
  body.getColumn(5).format.font={name:'Consolas',size:10,color:'#183853'}
  for(let i=1;i<data.length;i++){
   const lines=data[i][5].split('\n').reduce((n,s)=>n+Math.ceil(s.length/153),0)
   a.getRow(i).format.rowHeight=Math.min(405,lines*15+10)
  }
 }
 if(name==='试题'){
  a.getColumn(0).format.columnWidthPx=130
  for(let i=1;i<data.length;i++){
   const lines=Math.max(...data[i].map((v,j)=>String(v??'').split('\n').reduce((n,line)=>
    n+Math.max(1,Math.ceil(line.replace(/[^\x00-\x7F]/g,'xx').length*8/(widths[j]-14))),0)))
   a.getRow(i).format.rowHeight=Math.min(405,Math.max(48,lines*16+12))
  }
 }
 s.freezePanes.freezeRows(1)
 s.freezePanes.freezeColumns(1)
}
w.recalculate()
const dir=process.env.SOLIDITY_OUTPUT_DIR||'question-bank/solidity',file=dir+(practice?'/Solidity-Practice.xlsx':'/Solidity.xlsx')

await (await SpreadsheetFile.exportXlsx(w)).save(file)
const b=await SpreadsheetFile.importXlsx(await FileBlob.load(file))
for(const [name,data,widths] of sheets){
 const got=b.worksheets.getItem(name).getRangeByIndexes(0,0,data.length,widths.length).values
 for(let i=0;i<data.length;i++)assert.deepEqual(got[i],data[i])
 console.log(name,got.length)
}
console.log((await b.inspect({kind:'sheet',include:'id,name'})).ndjson)
console.log((await b.inspect({kind:'match',searchTerm:'#REF!|#DIV/0!|#VALUE!|#NAME\\?|#N/A|#NUM!|#NULL!',options:{useRegex:true,maxResults:5}})).ndjson)
if(process.env.SOLIDITY_PREVIEW_DIR){
 const image=await b.render({sheetName:'合约测试',range:'A1:F2',scale:1,format:'png'})
 await writeFile(process.env.SOLIDITY_PREVIEW_DIR+'/'+(practice?'practice':'base')+'.png',new Uint8Array(await image.arrayBuffer()))
}
