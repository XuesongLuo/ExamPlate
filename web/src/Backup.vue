<script setup lang="ts">
import {ref,onMounted,onBeforeUnmount} from 'vue'
type Snapshot={file:string,created:number,reason:string,sha256:string,counts:{exams:number,attempts:number,receipts:number,answers:number,grades:number,sample:string|null}}
type Status={dir:string,free:number|null,backup_free:number|null,warning?:string,health:{busy:boolean,error?:string,write_error?:number},list:Snapshot[]}
const props=defineProps<{prefix?:string,portable?:boolean,csrf:string,data:string,page:string}>()
const info=ref<Status>(),busy=ref(false),error=ref(''),message=ref(''),restored=ref<{target:string,info:Snapshot}>()
function date(t:number){return new Date(t*1000).toLocaleString('zh-CN')}
function space(n:number|null){return n==null?'未读取':(n/1024**3).toFixed(2)+' GB'}
async function request(path:string,body?:object){
 const res=await fetch((props.prefix||'')+'/admin/api/backups'+path,{method:body?'POST':'GET',cache:'no-store',headers:{'Content-Type':'application/json','X-CSRF-Token':props.csrf},body:JSON.stringify(body)})
 const result=await res.json()
 if(!res.ok)throw Error(result.message||'请求失败')
 return result
}
async function refresh(){
 try{info.value=await request('')}catch{error.value='备份状态不可用，请检查教师机服务。'}
}
async function run(snapshot?:Snapshot){
 if(busy.value)return
 if(snapshot&&!confirm('将 '+date(snapshot.created)+' 的快照还原至全新目录，当前数据库继续使用。确认创建副本？'))return
 busy.value=true
 message.value=error.value=''
 restored.value=undefined
 try{
  if(snapshot)restored.value=await request('/restore',{file:snapshot.file})
  else{await request('',{});message.value='备份完成，已核对完整性、数量及样本摘要。'}
 }catch(e){error.value=String(e)}
 finally{await refresh();busy.value=false}
}
let timer:number
onMounted(()=>{refresh();timer=window.setInterval(refresh,5000)})
onBeforeUnmount(()=>clearInterval(timer))
</script>
<template>
 <div v-if="info">
  <p role="alert" class="warn" v-if="info.health.error||info.warning">备份异常　{{info.health.error||info.warning}}。请检查空间、介质或目录权限后重试。</p>
  <p role="alert" class="warn" v-if="info.health.write_error">{{date(info.health.write_error)}} 出现写入或收卷异常。请检查教师机磁盘，核对学生未同步提示。</p>
  <p role="alert" class="warn" v-if="info.free!==null&&info.free<1073741824">数据盘剩余空间不足 1 GB，请及时处理。</p>
  <details v-if="page==='监考'" class="backup-summary">
   <summary>{{info.health.busy?'备份中':info.list.length?'最近快照　'+date(info.list[0].created):'暂无备份'}} · 备份设置</summary>
   <p>数据目录　{{data}}　可用 {{space(info.free)}}<br>备份目录　{{info.dir}}　可用 {{space(info.backup_free)}}</p>
   <p class="warn" v-if="info.dir.slice(0,2).toLowerCase()===data.slice(0,2).toLowerCase()">备份与原库在同一盘符，建议指定独立介质。</p>
   <button :disabled="busy||info.health.busy" @click="run()">{{busy?'处理中…':'立即备份'}}</button>
   <span v-if="message">{{message}}</span>
  </details>
  <section v-if="page==='备份'">
   <div class="line"><b>{{info.health.busy?'备份中':info.list.length?'最近快照　'+date(info.list[0].created):'暂无备份'}}</b>
    <button :disabled="busy||info.health.busy" @click="run()">{{busy?'处理中…':'立即备份'}}</button>
   </div>
   <p>数据盘可用 {{space(info.free)}}　备份目录 {{info.dir}}　可用 {{space(info.backup_free)}}</p>
   <p v-if="info.dir.slice(0,2).toLowerCase()===data.slice(0,2).toLowerCase()" class="warn">备份与原库在同一盘符。建议用启动参数指定独立介质。</p>
   <p v-if="message">{{message}}</p>
  </section>
  <section v-if="page==='备份'">
   <h2>恢复到新目录</h2>
   <p><span v-if="!portable">自动备份在开考、考试进行中每 5 分钟及结束后触发。</span><span v-else>请使用「立即备份」保存阅卷进度。</span>恢复只包含快照时刻的数据，不覆盖原库。</p>
   <div v-if="restored">
    <b>校验通过　{{restored.target}}</b>
    <p>已还原 {{date(restored.info.created)}} 的 {{restored.info.counts.exams}} 场考试、{{restored.info.counts.attempts}} 份答卷和 {{restored.info.counts.receipts}} 张回执。</p>
    <p>当前仍使用原库。确认切换时，先停止服务，再以新目录启动。</p>
    <p v-if="portable">关闭阅卷程序，将原 work 目录改名保留，将恢复副本移至程序旁并命名为 work，再打开原考试档案。</p>
    <pre v-else>.\examplate.exe "{{restored.target}}"</pre>
   </div>
   <article v-for="s in info.list" :key="s.file">
    <div class="line"><strong>{{date(s.created)}} · {{s.reason}}</strong>
     <button class="alt" :disabled="busy||info.health.busy" @click="run(s)">校验并恢复副本</button></div>
    <p>{{s.counts.exams}} 场考试　{{s.counts.attempts}} 份答卷　{{s.counts.answers}} 条答案　{{s.counts.receipts}} 张回执　{{s.counts.grades}} 条评分</p>
    <details><summary>{{s.file}}</summary><p>SHA-256　{{s.sha256}}</p><p>样本答案摘要　{{s.counts.sample||'暂无答案'}}</p></details>
   </article>
  </section>
 </div>
 <p v-if="error" class="warn">{{error}}</p>
</template>
<style scoped>.backup-summary{font-size:14px;color:#4b6275;margin:8px 0;overflow-wrap:anywhere}.backup-summary summary{cursor:pointer}article{border-top:1px solid #dde5ed;padding:16px 0}summary{cursor:pointer}section{overflow-wrap:anywhere}</style>
