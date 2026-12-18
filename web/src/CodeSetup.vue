<script setup lang="ts">
import type {Code} from './coding'
const c=defineModel<Code>({required:true})
function form(){
 if(c.value.mode==='多文件项目'){
  c.value.language='Solidity'
  c.value.template=''
 }else c.value.files=[]
}
function add(path='',source=''){
 const i=c.value.files.length
 c.value.files.push({file_id:'f'+(i+1),path,source,editable:true,default_open:i===0})
}
function example(){
 if(c.value.files.length&&!confirm('替换当前文件列表？'))return
 c.value.files=[]
 for(const [i,name] of ['OwnableSimple','IStudentManager','StudentManager','TaskManager','RewardManager'].entries()){
  const start='// SPDX-License-Identifier: MIT\npragma solidity ^0.8.20;\n'
  const body=[
   'contract OwnableSimple {\n    address public owner = msg.sender;\n    modifier onlyOwner() { require(msg.sender == owner); _; }\n}',
   'interface IStudentManager {\n    function points(address student) external view returns (uint256);\n    function deduct(address student, uint256 amount) external;\n}',
   'import "./OwnableSimple.sol";\ncontract StudentManager is OwnableSimple {\n    // 实现积分登记、查询和授权扣减\n}',
   'contract TaskManager {\n    // 发放任务奖励并防止重复领取\n}',
   'import "./IStudentManager.sol";\ncontract RewardManager {\n    // 调用积分接口、更新库存、发送兑换事件\n}'
  ][i]
  add('contracts/'+name+'.sol',start+body+'\n')
  c.value.files[i].editable=i>=2
  c.value.files[i].default_open=i===2
 }
 c.value.version='0.8.20'
}
async function upload(e:Event){
 const input=e.target as HTMLInputElement
 for(const f of Array.from(input.files??[]))add('contracts/'+f.name,await f.text())
 input.value=''
}
</script>
<template>
 <div class="fields">
  <label>代码形式<select v-model="c.mode" @change="form"><option v-for="m in ['独立编程','程序补全','程序改错','多文件项目']" :key="m">{{m}}</option></select></label>
  <label>语言<select v-model="c.language" :disabled="c.mode==='多文件项目'"><option v-for="l in ['Java','Python','C++','Solidity','纯文本']" :key="l">{{l}}</option></select></label>
  <label>目标版本<input v-model="c.version"></label>
 </div>
 <template v-if="c.mode==='多文件项目'">
  <nav><button @click="add()">添加文件</button><button class="alt" @click="example">载入五文件样例</button></nav>
  <label>批量读取 .sol 文件<input type="file" multiple accept=".sol" @change="upload"></label>
  <p>请核对相对路径。保存试卷时检查本地引用，未执行编译。</p>
  <details v-for="(f,i) in c.files" :key="i">
   <summary>{{f.path||'新文件'}} · {{f.editable?'可编辑':'只读'}} {{f.default_open?'· 默认打开':''}}</summary>
   <label>相对路径<input v-model.trim="f.path"></label>
   <label><input type="checkbox" v-model="f.editable">可编辑</label>
   <label><input type="radio" name="active" :checked="f.default_open" @change="c.files.forEach(v=>v.default_open=v===f)">默认打开</label>
   <textarea v-model="f.source" rows="8" aria-label="初始源码"></textarea>
   <button class="alt" @click="c.files.splice(i,1)">删除文件</button>
  </details>
 </template>
 <label v-else>初始代码 <span v-if="c.mode==='程序补全'"><span v-pre>（使用 {{blank_1}} 等唯一编号）</span></span><textarea rows="6" v-model="c.template"></textarea></label>
 <label>输入说明<input v-model="c.input"></label><label>输出说明<input v-model="c.output"></label>
 <label>公开样例<textarea v-model="c.example"></textarea></label>
 <h3>人工评分项</h3>
 <div v-for="(r,i) in c.rubric" :key="i" class="fields">
  <label>评分项<input v-model.trim="r.name"></label>
  <label>满分<input type="number" min="0.01" step="0.01" :value="r.points/100" @input="r.points=Math.round(Number(($event.target as HTMLInputElement).value)*100)"></label>
  <label>内部给分说明<input v-model="r.guide"></label>
  <label><input type="checkbox" v-model="r.public">公开名称和分值</label>
  <button class="alt" @click="c.rubric.splice(i,1)">删除评分项</button>
 </div>
 <button class="alt" @click="c.rubric.push({name:'',points:100,guide:'',public:false})">添加评分项</button>
 <p>合计 {{c.rubric.reduce((n,r)=>n+r.points,0)/100}} 分。组卷前须与卷面分值一致。</p>
</template>
<style scoped>
.fields{display:grid;grid-template-columns:repeat(auto-fit,minmax(130px,1fr));gap:10px;align-items:center}
details {padding:10px;background:#f2f6f9;margin:6px}
summary{cursor:pointer}
</style>
