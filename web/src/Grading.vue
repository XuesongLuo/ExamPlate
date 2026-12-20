<script setup lang="ts">
import {ref,onMounted,computed} from 'vue'
import {api} from './api'
const props=defineProps<{id:string,csrf:string}>()
type Review={
 package:{id:string,generation:number,items:{language:string,result:string}[]},
 rows:{suggestion:number|null,confirmed:number|null}[],
 changes:{index:number,cents:number,time:number,reason:string}[]|null
}
const data=ref<Review>(),busy=ref(false),error=ref(''),editing=ref(-1),points=ref(''),reason=ref('')
const path='/studio/queue/review'
const count=computed(()=>data.value?.rows.filter(r=>r.confirmed!==null).length)
const show=(v:number|null)=>v===null?'—':(v/100).toFixed(2)
async function request(body?:object){
 busy.value=true;error.value=''
 try{
  const next:Review=await api(path,body?'POST':'GET',body,props.csrf)
  if(next.package.id!==props.id)throw Error('批次已变化，请刷新')
  data.value=next;editing.value=-1
 }catch(e){error.value=String(e)}
 finally{busy.value=false}
}
onMounted(()=>request())
function download(){
 const a=document.createElement('a')
 a.href=URL.createObjectURL(new Blob([JSON.stringify(data.value?.package)],{type:'application/json'}))
 a.download='fixture-'+props.id+'.json';a.click()
 setTimeout(()=>URL.revokeObjectURL(a.href),1000)
}
async function upload(event:Event){
 const input=event.target as HTMLInputElement,file=input.files?.[0]
 input.value=''
 if(!file)return
 try{
  if(file.size>1024*1024)throw Error('文件过大')
  await request({action:'Import',package:JSON.parse(await file.text())})
 }catch{error.value='请选择 1 MB 以内的演练结果 JSON 文件'}
}
function start(i:number){
 editing.value=i;reason.value='';error.value=''
 const r=data.value!.rows[i],v=r.confirmed??r.suggestion
 points.value=v===null?'':show(v)
}
function save(){
 const v=points.value.trim()
 if(!/^(?:[0-4](?:\.\d{1,2})?|5(?:\.0{1,2})?)$/.test(v)||!reason.value.trim()){
  error.value='请输入 0 至 5 分，最多两位小数，并填写复核说明。';return
 }
 request({action:'Confirm',id:props.id,generation:data.value!.package.generation,revision:data.value!.changes?.length??0,index:editing.value,cents:Math.round(Number(v)*100),reason:reason.value})
}
function withdraw(){
 if(confirm('撤回后旧结果包将失效，需重新核验本批记录。'))request({action:'Withdraw',id:props.id,generation:data.value!.package.generation})
}
</script>
<template>
<section class="review" :aria-busy="busy">
 <h2>评分复核 · 内置演练</h2>
 <p>仅用于验证评分流程，不计入考试成绩。每项 5 分，两组加法分别占 2 分和 3 分。超时或编译错误建议 0 分，Solidity 仅检查编译，留给教师评分。</p>
 <p v-if="error" role="alert">{{error}} <button @click="request()" :disabled="busy">刷新复核记录</button></p>
 <fieldset v-if="data" :disabled="busy">
  <div class="tools">
   <button v-if="!data.rows.length" @click="request({action:'Import',package:data.package})">核验本批并生成建议分</button>
   <button class="alt" @click="download">保存结果包</button>
   <label>导入结果包 <input type="file" accept=".json" @change="upload"></label>
   <template v-if="data.rows.length">
    <button v-if="!count" class="alt" @click="withdraw">撤回本次导入</button>
    <a :href="path+'/'+id+'/xlsx'" download>导出演练成绩 Excel</a>
   </template>
  </div>
  <template v-if="data.rows.length">
   <p role="status">已确认 {{count}} / 8 项。待阅项导出时教师分留空。</p>
   <div class="grid"><table>
    <thead><tr><th>样例</th><th>执行结果</th><th>建议分</th><th>教师确认分</th><th>操作</th></tr></thead>
    <tbody><template v-for="(r,i) in data.rows" :key="i">
     <tr><td>{{i+1}} · {{data.package.items[i].language}}</td><td>{{data.package.items[i].result}}</td><td>{{show(r.suggestion)}}</td><td>{{r.confirmed===null?'待阅':show(r.confirmed)}}</td>
      <td><button class="alt" @click="start(i)">{{r.confirmed===null?'复核':'改分'}}</button></td></tr>
     <tr v-if="editing===i"><td colspan="5"><form @submit.prevent="save">
      <label>教师分 <input v-model="points" inputmode="decimal" size="6" required></label>
      <label>复核说明 <input v-model="reason" maxlength="200" required></label>
      <button>确认分数</button><button type="button" class="alt" @click="editing=-1">取消</button>
     </form></td></tr>
    </template></tbody>
   </table></div>
   <details v-if="data.changes?.length"><summary>评分历史（{{data.changes.length}}）</summary>
    <p v-for="(m,k) in data.changes" :key="k">{{new Date(m.time*1000).toLocaleString()}} · 样例 {{m.index+1}} · {{show(m.cents)}} 分　{{m.reason}}</p>
   </details>
  </template>
 </fieldset>
</section>
</template>
<style scoped>
fieldset{border:0;margin:0;padding:0;min-width:0}.tools,form{display:flex;align-items:center;gap:12px;flex-wrap:wrap}.grid{overflow:auto}table{width:100%;border-collapse:collapse;white-space:nowrap}th,td{text-align:left;padding:8px 12px;border-bottom:1px solid #dce7e9}th,form{background:#edf6f5}form{padding:12px}input{width:auto;max-width:220px}details{margin-top:14px;overflow-wrap:anywhere}summary,a{color:#116656;cursor:pointer;font-weight:600}[role=alert]{color:#9a3012}
</style>
