<script setup lang="ts">
import {ref,onMounted,computed} from 'vue'
import {api,time} from './api'
import {loadStatus,type Status} from './status'
import Studio from './Studio.vue'
import Backup from './Backup.vue'
import Collection from './Collection.vue'
import Judge from './Judge.vue'
const copied=ref('')
async function copy(){
 try{await navigator.clipboard.writeText(info.value!.student_url!);copied.value='已复制'}
 catch{copied.value='请选中地址手动复制'}
}
import Review from './Review.vue'
const group=ref(''),exam=ref(0),sessions=ref<{id:number,title:string,status:string,ends_at:number|null}[]>([])
import Library from './Library.vue'
type Row={method:string|null,answered:number,title:string,exam_id:number,id:number,name:string,class_name:string,student_no:string,request_id:number|null,heartbeat:number,saved_at:number|null}
const page=ref('监考')
const review=ref<InstanceType<typeof Review>>()
function navigate(p:string){
 if(page.value===p)return
 if(review.value)review.value.guard(()=>page.value=p)
 else page.value=p
}
const info=ref<Status>(),rows=ref<Row[]>([]),clock=ref(0),error=ref('')
const testing=ref(false),switching=ref(false),testError=ref('')
async function toggleTests(){
 switching.value=true
 testError.value=''
 try{
  testing.value=(await api('/admin/api/self-test','POST',!testing.value,info.value?.csrf,undefined,90000)).enabled
 }catch(e){testError.value=(e as Error).message}
 finally{switching.value=false}
}
const scope=computed(()=>rows.value.filter(r=>(!exam.value||exam.value===r.exam_id)&&(!group.value||group.value===r.class_name)))
const selected=computed(()=>sessions.value.find(e=>e.id===exam.value))
const running=computed(()=>sessions.value.filter(e=>e.status==='running'))
const filter=ref('全部')
const online=(r:Row)=>clock.value-r.heartbeat<30
const attendees=computed(()=>Array.from(new Map(scope.value.map(r=>[r.id,r])).values()))
const matches:Record<string,(r:Row)=>boolean>={
 '全部':()=>true,'在线':r=>!r.method&&online(r),'离线':r=>!r.method&&!online(r),
 '未交':r=>!r.method,'已交':r=>!!r.method,'待审批':r=>!!r.request_id
}
const metrics=computed(()=>Object.keys(matches).map(label=>({
 label,count:attendees.value.filter(matches[label]).length
})))
const priority=(r:Row)=>r.request_id?0:r.method?3:online(r)?2:1
const visible=computed(()=>scope.value.filter(matches[filter.value]).sort((a,b)=>priority(a)-priority(b)))
const elapsed=ref(0)
let measured=0
const left=computed(()=>{
 const e=selected.value??(running.value.length===1?running.value[0]:undefined)
 if(!e||!e.ends_at||e.status!=='running')return ''
 const n=Math.max(0,e.ends_at-clock.value-elapsed.value)
 return Math.floor(n/60)+':'+String(n%60).padStart(2,'0')
})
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
  const status=await loadStatus(true)
  if(info.value&&status.csrf!==info.value.csrf){error.value='服务已重启，请重新打开页面';return}
  if(status.portable&&!info.value)page.value='阅卷'
  info.value=status
  if(status.portable){error.value='';return}
  const data=await api('/admin/api/sample/monitor')
  if(!saving.value&&interval.value!==data.autosave){
   interval.value=selection.value=data.autosave
   notice.value=''
  }
  rows.value=data.rows
  if(!switching.value){testing.value=!!data.self_test}
  sessions.value=data.exams
  clock.value=data.server_time
  measured=performance.now()
  elapsed.value=0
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
onMounted(()=>{
 refresh()
 setInterval(refresh,5000)
 setInterval(()=>elapsed.value=Math.floor((performance.now()-measured)/1000),1000)
})
</script>
<template>
 <p role="alert" v-if="error&&info?.studio" class="warn">{{error}}</p>
 <Studio v-if="info?.studio" :csrf="info.csrf!"/>
 <template v-else>
 <header class="teacher-head"><strong><span class="logo">考</span> 机房考试</strong>
  <nav aria-label="教师功能"><button v-for="p in info?.portable?(info.exam_judge?['阅卷','判题','备份']:['阅卷','备份']):['监考','题库','导入','组卷','试卷','考试','测试用例','收卷与导出','备份']" :key="p" :class="{alt:page!==p}" @click="navigate(p)">{{p}}</button></nav><span>{{info?.portable?'离线阅卷 · 仅本机':'教师端'}}</span></header>
 <main :class="{monitor:page==='监考'}">
  <p v-if="info?.portable">评分保存到 {{info.data_dir}}。请定期备份，关闭程序后再移动整个目录。</p>
  <Backup :portable="info?.portable" v-if="info" :page="page" :csrf="info.csrf!" :data="info.data_dir!"/>
  <Judge v-if="info&&(page==='判题'||page==='测试用例')" :portable="info.portable" :csrf="info.csrf!"/>
  <div v-if="info&&!info.portable" v-show="!['监考','测试用例','收卷与导出','阅卷','备份','判题'].includes(page)"><Library :page="page" :csrf="info.csrf!" @go="navigate"/></div>
  <Collection v-if="info&&!info.portable&&page==='收卷与导出'" :csrf="info.csrf!"/>
  <Review :portable="info?.portable" ref="review" v-if="info&&page==='阅卷'" :csrf="info.csrf!" />
  <template v-if="page==='监考'">
   <div class="line heading">
    <h1>考场监控</h1>
    <span v-if="left" class="remaining">{{!selected?'#'+running[0].id+' '+running[0].title+' · ':''}}剩余 {{left}}</span>
    <span v-else-if="selected">{{selected.status==='ended'?'已结束':'进行中'}}</span>
    <span v-else>{{running.length}} 场进行中</span>
    <span class="stamp">{{clock?'更新于 '+time(clock):'正在连接'}} · 每 5 秒刷新</span>
    <button class="alt" @click="refresh">刷新</button>
   </div>
   <p class="warn" role="alert" v-if="error">{{error}}</p>
   <div v-if="info&&!info.portable" class="line">
    <span v-if="info.browser_ready">学生免安装浏览器已校验 · 190 MB</span>
    <span v-else class="warn">免安装浏览器不可用，请检查程序同目录的 ExamBrowser.zip 并重启平台。</span>
    <a :href="info.student_url+'browser'" target="_blank" rel="noopener">打开学生浏览器检查页</a>
   </div>
   <div class="line">
    <button class="alt" :disabled="switching" @click="toggleTests">{{switching?'切换中…':testing?'关闭学生本地自测':'开启学生本地自测'}}</button>
    <span>Python、Java、C、C++ · 全部场次 · 学生浏览器本地运行公开用例，不计分。重启后关闭。</span>
    <span class="warn" v-if="testError" role="alert">{{testError}}</span>
   </div>
   <div class="line filters">
    <select aria-label="监考场次" v-model="exam" @change="group='';filter='全部'"><option :value="0">全部场次</option><option v-for="s in sessions" :key="s.id" :value="s.id">#{{s.id}} {{s.title}} · {{s.status==='running'?'进行中':'已结束'}}</option></select>
    <select aria-label="监考班级" v-model="group" @change="filter='全部'"><option value="">全部班级</option><option v-for="g in new Set(rows.filter(r=>!exam||r.exam_id===exam).map(r=>r.class_name))" :key="g">{{g}}</option></select>
    <button v-if="selected?.status==='running'" class="end" @click="end(exam)">提前结束考试</button>
    <span class="entry" v-if="info">学生入口　{{info.student_url}} {{info.student_url?.includes('127.0.0.1')?'（仅本机）':''}}</span>
    <button class="alt" v-if="info" @click="copy">{{copied||'复制地址'}}</button>
   </div>
   <div class="metrics">
    <button v-for="m in metrics" :key="m.label" :aria-pressed="filter===m.label" :class="{attention:m.count&&['离线','待审批'].includes(m.label)}" @click="filter=m.label">
     <span>{{m.label==='全部'?'已登记':m.label==='待审批'?'待审批换机':m.label}}</span><strong>{{m.count}}</strong>
    </button>
   </div>
   <section class="roster">
    <div class="line">
     <strong>答卷与换机申请</strong>
     <span>在线、离线仅统计未交卷学生 · 按答卷计数</span>
     <button v-if="filter!=='全部'" class="alt" @click="filter='全部'">取消筛选 · {{filter}}</button>
    </div>
    <p v-if="!rows.length">等待学生登记。请在「考试」页发布并开始考试。</p>
    <p v-else-if="!visible.length">当前条件下没有答卷。</p>
   <table v-else>
    <thead><tr><th>场次</th><th>班级</th><th>学号</th><th>姓名</th><th>已答</th><th>连接</th><th>最后心跳</th><th>状态</th><th>最后保存</th><th>换机申请</th></tr></thead>
    <tbody><tr v-for="r in visible" :key="r.id+'-'+r.request_id">
     <td>#{{r.exam_id}} {{r.title}}</td><td>{{r.class_name}}</td><td>{{r.student_no}}</td><td>{{r.name}}</td>
     <td>{{r.answered}}</td><td><span :class="{warn:!r.method&&!online(r),live:!r.method&&online(r)}">{{r.method?'—':online(r)?'在线':'离线'}}</span></td><td>{{time(r.heartbeat)}}</td><td>{{r.method||"作答中"}}</td><td>{{time(r.saved_at)}}</td>
     <td><button v-if="r.request_id" @click="approve(r)">批准换机 #{{r.request_id}}</button><span v-else>—</span></td>
    </tr></tbody>
   </table>
   </section>
   <section class="settings">
    <div class="line">
     <strong>自动保存</strong>全部场次
     <label>保存间隔<select v-model="selection" :disabled="saving||!interval" @change="notice=''">
      <option v-for="n in [5,10,15,20,30]" :key="n" :value="n">{{n}} 秒{{n===5?'（默认）':''}}</option>
     </select></label>
     <button @click="applyInterval" :disabled="saving||!selection||selection===interval">应用间隔</button>
     <span role="status" v-if="notice">{{notice}}</span>
    </div>
    <details><summary>保存与换机说明</summary>
     <p>机械硬盘或虚拟机可先试 15 秒。间隔越长，还原时可能丢失的未同步内容越多。最后 30 秒恢复 5 秒档，切题、选择、标记和交卷仍立即同步。</p>
     <p>在线状态仅代表最近 30 秒收到心跳。只能恢复已确认的答案。批准换机前，请核对学生屏幕上的申请编号。</p>
    </details>
   </section>
  </template>
  <p v-if="!info&&error" class="warn">{{error}}</p>
 </main>
 </template>
</template>
<style scoped>
.teacher-head{background:#122f42;color:white;padding:0 3%;min-height:64px;justify-content:flex-start;gap:32px}
.teacher-head>span{margin-left:auto;color:#c6d7df;font-size:14px}
.teacher-head nav{gap:6px;margin:0}
.teacher-head nav button{margin:0;padding:8px 17px;border-radius:8px;background:#147765}
.teacher-head nav button.alt{background:none;color:#e5eff4}
.teacher-head nav button:hover{background:#255067}
main{margin-top:22px}
main.monitor{width:min(94%,1460px);margin-top:16px}
.monitor .line{justify-content:flex-start;gap:12px;font-size:14px;color:#526679}
.monitor h1{font-size:27px;margin:0;color:#132f42}
.monitor button{margin:0;padding:7px 14px;font-size:14px}
.stamp,.entry{margin-left:auto}
.remaining{color:#116352;font:bold 18px Consolas,monospace}
.filters{margin:14px 0}
.monitor select{font-size:14px;width:auto;max-width:32vw;margin:0;padding:8px 12px;min-width:132px}
.monitor .end{color:#9b392a;border:1px solid #eccbc6;background:#fff7f5}
.metrics{display:grid;grid-template-columns:repeat(6,minmax(0,1fr));gap:12px;margin-bottom:16px}
.metrics button{background:white;text-align:left;padding:12px 18px;border-radius:12px;border:1px solid #dbe4eb;color:#526679}
.metrics button:hover{border-color:#147765}
.metrics button[aria-pressed=true]{background:#e6f6f1;border-color:#147765;color:#0b6353}
.metrics strong{display:block;font:600 28px/1.35 Arial;color:#153449;margin-top:3px}
.metrics .attention strong{color:#b3441f}
.metrics button:nth-child(2) strong,.live{color:#117461}
.monitor section{border-radius:12px;padding:16px 20px}
.monitor strong{color:#153449}
.roster{max-height:58vh}
.roster table{font-size:14px;margin-top:12px}
.roster th{position:sticky;top:-16px;background:#f1f5f8;color:#4c6578;white-space:nowrap}
.roster td,.roster th{padding:10px 8px;overflow-wrap:anywhere}
.roster td:first-child{max-width:220px}
.roster tr:hover{background:#f6faf9}
.settings strong,.roster .line strong{font-size:17px}
.settings label{display:flex;align-items:center;gap:12px;margin:0}
.settings select{max-width:none}
.settings details{font-size:14px;color:#4d6577;margin-top:10px}
.settings summary{cursor:pointer}
@media(max-width:1100px){
 .teacher-head{gap:16px}
 .teacher-head nav button{padding:7px 11px}
 .metrics button{padding:10px}
 .roster td,.roster th{padding:8px 5px}
}
@media(max-width:900px){
 .teacher-head{padding:8px 3%;gap:6px;position:static}
 .teacher-head>span{display:none}
 .metrics{grid-template-columns:repeat(3,1fr);gap:6px}
 .entry{margin-left:0;overflow-wrap:anywhere}
 .roster table{min-width:780px}
 .monitor select{max-width:100%}
}
</style>
