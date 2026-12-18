<script setup lang="ts">
import {ref,onMounted,computed} from 'vue'
import {api,time} from './api'
import {loadStatus,type Status} from './status'
import Backup from './Backup.vue'
import Judge from './Judge.vue'
const copied=ref('')
async function copy(){
 try{await navigator.clipboard.writeText(info.value!.student_url!);copied.value='已复制'}
 catch{copied.value='请选中地址手动复制'}
}
import Review from './Review.vue'
const group=ref(''),exam=ref(0),sessions=ref<{id:number,title:string,status:string}[]>([])
import Library from './Library.vue'
type Row={method:string|null,answered:number,title:string,exam_id:number,id:number,name:string,class_name:string,student_no:string,request_id:number|null,heartbeat:number,saved_at:number|null}
const page=ref('监考')
const info=ref<Status>(),rows=ref<Row[]>([]),clock=ref(0),error=ref('')
const visible=computed(()=>rows.value.filter(r=>(!exam.value||exam.value===r.exam_id)&&(!group.value||group.value===r.class_name)))
async function end(id:number){
 const n=new Set(rows.value.filter(r=>r.exam_id===id&&!r.method).map(r=>r.id)).size
 if(!confirm('场次 #'+id+' 还有 '+n+' 份答卷未交。确定提前结束吗？')||!confirm('将按教师机最后确认的版本收卷，结束后不能继续作答。确认收卷？'))return
 try{await api('/admin/api/exams/'+id+'/end','POST',{unsubmitted:n},info.value?.csrf);await refresh()}
 catch{error.value='未交卷人数或考试状态发生变化，请刷新核对。'}
}
let busy=false
const interval=ref(0),selection=ref(0),saving=ref(false),notice=ref('')
async function applyInterval(){
 saving.value=true
 notice.value=''
 try{
  const result=await api('/admin/api/autosave','PUT',{seconds:selection.value},info.value?.csrf)
  interval.value=selection.value=result.seconds
  notice.value='已保存，在线学生将在下次心跳时更新。'
 }catch{notice.value='设置未确认，请刷新核对后重试。'}
 finally{saving.value=false}
}
async function refresh(){
 if(busy)return
 busy=true
 try{
  info.value=await loadStatus(true)
  const data=await api('/admin/api/sample/monitor')
  if(!saving.value&&interval.value!==data.autosave){
   interval.value=selection.value=data.autosave
   notice.value=''
  }
  rows.value=data.rows
  sessions.value=data.exams
  clock.value=data.server_time
  error.value=''
 }catch{error.value='无法更新，请检查教师机服务。下表可能已过时。'}
 finally{busy=false}
}
async function approve(r:Row){
 if(!confirm('请核对 '+r.name+' 的申请编号 '+r.request_id+'。批准后原设备立即失效，未同步内容不会转移。'))return
 try{
  await api('/admin/api/attempts/'+r.id+'/approve','POST',{request_id:r.request_id},info.value?.csrf)
  await refresh()
 }catch(e){error.value=String(e)}
}
onMounted(()=>{refresh();setInterval(refresh,5000)})
</script>
<template>
 <header><strong><span class="logo">考</span> 机房考试</strong>教师端</header>
 <main>
  <nav><button v-for="p in ['监考','题库','导入','组卷','考试','阅卷','判题','备份']" :key="p" :class="{alt:page!==p}" @click="page=p">{{p}}</button></nav>
  <Backup v-if="info" :page="page" :csrf="info.csrf!" :data="info.data_dir!"/>
  <Judge v-if="info&&page==='判题'" :csrf="info.csrf!"/>
  <Library v-if="info" v-show="!['监考','阅卷','备份','判题'].includes(page)" :page="page" :csrf="info.csrf!" @go="page=$event"/>
  <Review v-if="info&&page==='阅卷'" :csrf="info.csrf!" />
  <template v-if="page==='监考'">
  <h1>考场监控</h1>
  <section v-if="info">
   <b>学生入口　{{info.student_url}}</b>　<button class="alt" @click="copy">复制地址</button> {{copied}}
   <p v-if="info.student_url?.includes('127.0.0.1')">仅本机可用。可用另一浏览器模拟换机。</p>
   <p>数据目录　{{info.data_dir}}　请确认所在磁盘不会被还原。</p>
   <p>只可恢复教师机已确认的内容。在线换机请先核对学生屏幕上的申请编号。</p>
  </section>
  <section>
   <div class="line">
    <strong>答案自动保存 · 全部场次</strong>
    <label>保存间隔　<select v-model="selection" :disabled="saving||!interval" @change="notice=''">
     <option v-for="n in [5,10,15,20,30]" :key="n" :value="n">{{n}} 秒{{n===5?'（默认）':''}}</option>
    </select></label>
    <button @click="applyInterval" :disabled="saving||!selection||selection===interval">应用间隔</button>
   </div>
   <p role="status" v-if="notice">{{notice}}</p>
   <p>机械硬盘或虚拟机可先试 15 秒。长间隔会合并输入停顿，学生机还原时可能丢失更多未同步内容。</p>
   <p>切题、选择、标记和交卷仍立即同步。最后 30 秒恢复 5 秒档。此设置不改变心跳和数据库备份频率。</p>
  </section>
  <section>
   <div class="line"><strong>答卷与换机申请</strong><button @click="refresh">刷新</button></div>
   <p class="warn" v-if="error">{{error}}</p>
   <nav>
    <select aria-label="监考场次" v-model="exam" @change="group=''"><option :value="0">全部场次</option><option v-for="s in sessions" :key="s.id" :value="s.id">#{{s.id}} {{s.title}}</option></select>
    <select aria-label="监考班级" v-model="group"><option value="">全部班级</option><option v-for="g in new Set(rows.filter(r=>!exam||r.exam_id===exam).map(r=>r.class_name))" :key="g">{{g}}</option></select>
    <button v-if="sessions.some(s=>s.id===exam&&s.status==='running')" @click="end(exam)">提前结束考试</button>
   </nav>
   <p v-if="!rows.length">等待学生登记。请在「考试」页发布并开始考试。</p>
   <table v-else>
    <thead><tr><th>场次</th><th>班级</th><th>学号</th><th>姓名</th><th>已答</th><th>连接</th><th>最后心跳</th><th>状态</th><th>最后保存</th><th>换机申请</th></tr></thead>
    <tbody><tr v-for="r in visible" :key="r.id+'-'+r.request_id">
     <td>#{{r.exam_id}} {{r.title}}</td><td>{{r.class_name}}</td><td>{{r.student_no}}</td><td>{{r.name}}</td>
     <td>{{r.answered}}</td><td>{{clock-r.heartbeat<30?'在线':'离线'}}</td><td>{{time(r.heartbeat)}}</td><td>{{r.method||"作答中"}}</td><td>{{time(r.saved_at)}}</td>
     <td><button v-if="r.request_id" @click="approve(r)">批准换机 #{{r.request_id}}</button><span v-else>—</span></td>
    </tr></tbody>
   </table>
  </section>
  </template>
  <p v-if="!info&&error" class="warn">{{error}}</p>
 </main>
</template>
