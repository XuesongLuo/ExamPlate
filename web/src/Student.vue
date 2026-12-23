<script setup lang="ts">
import {ref,computed,onMounted,provide,nextTick} from 'vue'
import CodeAnswer from './CodeAnswer.vue'
import {initial,wire,answered,planSave,type Code} from './coding'
import {api,HttpError,randomId,time} from './api'
import {cache,prepare,changes,acknowledge,type Draft,type Sheet,type Answer} from './draft'
type Item={coding?:Code,id:string,title:string,prompt:string,example?:string,kind?:string,options?:string[],points?:number}
type Paper={self_test:boolean,attempt:{title:string,id:number,exam_id:number,student_no:string,name:string,class_name:string,revision:number,saved_at:number|null,current_item_id:string,ends_at:number},session_tag:string,server_time:number,items:Item[],answers:Answer[]}
const lookup=ref(0),checkReceipt=ref(false)
const who=ref({exam_id:0,class_name:'',student_no:'',name:''})
const exams=ref<{id:number,title:string,classes:string[],ends_at:number}[]>([])
const chosen=computed(()=>exams.value.find(e=>e.id===who.value.exam_id))
async function list(auto=false){
 try{
  exams.value=await api('/api/exams')
  if(auto||!chosen.value){
   who.value.exam_id=exams.value[0]?.id??0
   who.value.class_name=''
  }
 }catch{error.value='无法获取考试列表，请检查网络。'}
}
function choose(value:string){
 if(!current.value)return
 if(item.value?.kind==='多选'&&value){
  const values=new Set(current.value.value.split(',').filter(Boolean))
  if(values.has(value))values.delete(value)
  else values.add(value)
  current.value.value=[...values].sort().join(',')
 }else current.value.value=value
 edit()
 void flush()
}
async function switchExam(){
 if((dirty.value&&seconds.value)||sending.value)return
 if(state.value==='receipt'){who.value.name='';who.value.student_no=''}
 finishing.value=false
 state.value='loading'
 draft.value=paper.value=conflict.value=undefined
 error.value=''
 await list(true)
 state.value='login'
}
const state=ref<'loading'|'login'|'waiting'|'exam'|'expired'|'receipt'>('loading')
const paper=ref<Paper>(),draft=ref<Draft>(),conflict=ref<Sheet>()
const error=ref(''),warning=ref(''),waiting=ref(0),busy=ref(false),sending=ref(false),seconds=ref(0)
const local=computed(()=>draft.value?.local)
const current=computed(()=>local.value?.answers.find(a=>a.item_id===local.value?.current_item_id))
const item=computed(()=>paper.value?.items.find(i=>i.id===local.value?.current_item_id))
const pending=computed(()=>draft.value?changes(draft.value.base,draft.value.local):[])
const count=computed(()=>pending.value.length)
const rejected=ref<Record<string,string>>({})
const single=ref(false)
const plan=computed(()=>{
 const valid=pending.value.filter(a=>rejected.value[a.item_id]!==a.value)
 const result=planSave(valid,paper.value?.items??[],draft.value?.base.answers??[])
 for(const a of pending.value)if(rejected.value[a.item_id]===a.value)
  result.issues.push({id:a.item_id,message:'内容过长或格式错误，请修改后重试'})
 return result
})
function locate(issue:{id:string,file?:string}){
 if(!local.value||conflict.value||!seconds.value||finishing.value)return
 local.value.current_item_id=issue.id
 if(issue.file&&current.value){
  const data=JSON.parse(current.value.value)
  data.active_file_id=issue.file
  if(!data.open_file_ids.includes(issue.file))data.open_file_ids.push(issue.file)
  current.value.value=JSON.stringify(data)
 }
 persist()
 void flush()
}
const dirty=computed(()=>count.value>0||draft.value?.batch||local.value?.current_item_id!==draft.value?.base.current_item_id)
const status=computed(()=>error.value || (sending.value?'正在保存…':dirty.value?'待同步':paper.value?.attempt.saved_at?'已保存到教师机 '+time(paper.value.attempt.saved_at):'等待作答'))
let key='',until=0,delay=1000,nextTry=0,retry:number,debounce:number
const configured=ref(5)
const interval=computed(()=>seconds.value<=30?5:configured.value)
let due=Infinity
function schedule(){
 // A pause or a longer setting must never postpone an already scheduled save.
 due=Math.min(due,performance.now()+interval.value*(900+Math.random()*100))
}
function calibrate(t:number,end:number){
 until=performance.now()+1000*(end-t)
 tick()
}
function tick(){
 seconds.value=Math.max(0,Math.ceil((until-performance.now())/1000))
 if(state.value!=='exam'||!seconds.value||due===Infinity)return
 if(performance.now()>=due||seconds.value<=5||due>performance.now()+interval.value*1000){
  due=Infinity
  void flush()
 }
}
type Receipt={number:string,submitted:number,method:string,revision:number}
const receipt=ref<Receipt>(),finishing=ref(false),unsynced=ref(false)
function received(r:Receipt){
 if(state.value==='receipt')return
 unsynced.value=!!dirty.value&&(r.method!=='主动交卷'||!finishing.value)
 receipt.value=r
 finishing.value=false
 if(key)void cache(key,null).catch(cacheFailed)
 key=''
 state.value='receipt'
 paper.value=draft.value=conflict.value=undefined
}
function codeEdit(value:string,immediate:boolean){
 if(!current.value||finishing.value)return
 current.value.value=value
 edit()
 if(immediate)void flush()
}
function submit(){
 if(!draft.value||!paper.value||finishing.value||conflict.value||seconds.value<=0)return
 if(plan.value.issues.length){locate(plan.value.issues[0]);return}
 const empty=draft.value.local.answers.filter((a,i)=>!answered(paper.value!.items[i].coding,a.value)).map(a=>a.item_id)
 if(!confirm('未答题：'+(empty.join('、')||'无')+'。未同步 '+count.value+' 题，剩余 '+seconds.value+' 秒。确认交卷后不能再修改。'))return
 finishing.value=true
 nextTry=0
 void flush()
}
function sheet(p:Paper):Sheet{
 return {current_item_id:p.attempt.current_item_id,answers:p.items.map(i=>p.answers.find(a=>a.item_id===i.id)??{item_id:i.id,value:initial(i.coding),flagged:false})}
}
function cacheFailed(){warning.value='本地缓存不可用，请保持联网。'}
function persist(){
 if(key&&draft.value)void cache(key,dirty.value?draft.value:null).catch(cacheFailed)
}
function invalid(){
 finishing.value=false
 state.value='expired'
 error.value='会话失效或已换机，本页不能再保存。'
}
async function enter(register=false){
 if(busy.value)return
 busy.value=true
 try{
  if(register&&checkReceipt.value){
   const data=await api('/api/receipt','POST',{...who.value,exam_id:lookup.value})
   checkReceipt.value=false
   received(data.receipt)
   return
  }
  if(register)await api('/api/join','POST',who.value)
  const data=await api('/api/attempt')
  error.value=''
  if(data.receipt){received(data.receipt);return}
  if(data.pending){waiting.value=data.pending;state.value='waiting';return}
  const p:Paper=data
  disconnected.value=false
  filter.value='全部'
  configured.value=data.autosave??5
  due=Infinity
  rejected.value={}
  single.value=false
  clearTimeout(debounce)
  key=''
  conflict.value=undefined
  delay=1000
  nextTry=0
  warning.value=''
  paper.value=p
  calibrate(p.server_time,p.attempt.ends_at)
  const base=sheet(p)
  draft.value={base,revision:p.attempt.revision,local:structuredClone(base)}
  try{
   const tab=sessionStorage.tabId??=randomId()
   key=[p.attempt.exam_id,p.attempt.id,p.session_tag,tab].join('/')
   const saved=await cache(key)
   if(saved){
    draft.value=saved
    if(saved.revision!==p.attempt.revision&&!saved.batch) conflict.value=base
   }
  }catch{cacheFailed()}
  finishing.value=!!draft.value?.batch?.submit
  state.value='exam'
  void flush()
 }catch(e){
  if(e instanceof HttpError&&e.status===401){
   if(state.value==='waiting')error.value='换机申请已失效，请重新登记。'
   await list(true)
   state.value='login'
  }else{
   error.value=e instanceof HttpError?e.message:'暂时无法连接教师机，请检查网络。'
   if(state.value!=='waiting')state.value='login'
  }
 }finally{busy.value=false}
}
function edit(){
 persist()
 clearTimeout(debounce)
 schedule()
 if(interval.value===5)debounce=window.setTimeout(flush,800)
}
function select(id:string){
 if(!local.value)return
 local.value.current_item_id=id
 persist()
 void flush()
}
function tab(e:KeyboardEvent){
 const area=e.target as HTMLTextAreaElement
 area.setRangeText('\t',area.selectionStart,area.selectionEnd,'end')
 current.value!.value=area.value
 edit()
}
function resolve(useLocal:boolean){
 const d=draft.value!
 d.base=conflict.value!
 d.revision=paper.value!.attempt.revision
 delete d.batch
 if(!useLocal)d.local=JSON.parse(JSON.stringify(d.base))
 else for(const [i,a] of d.local.answers.entries()){
  const config=paper.value!.items[i].coding
  if(config?.mode!=='多文件项目')continue
  const value=JSON.parse(a.value)
  value.files=config.files.filter(f=>f.editable).map(f=>({file_id:f.file_id,source:value.files.find((v:{file_id:string})=>v.file_id===f.file_id)?.source??f.source}))
  a.value=JSON.stringify(value)
 }
 conflict.value=undefined
 error.value=''
 persist()
 void flush()
}
async function latest(){
 const data=await api('/api/attempt')
 if(data.receipt){received(data.receipt);return}
 if(data.session_tag!==paper.value?.session_tag){invalid();return}
 paper.value=data
 conflict.value=sheet(data)
}
async function flush(){
 const d=draft.value,p=paper.value
 if(!d||!p||!seconds.value||sending.value||conflict.value||state.value!=='exam'||performance.now()<nextTry)return
 due=Infinity
 clearTimeout(debounce)
 const existing=!!d.batch
 if(!existing&&plan.value.issues.length)finishing.value=false
 const b=prepare(d,single.value?plan.value.eligible.slice(0,1):plan.value.eligible)??(finishing.value?{request_id:randomId(),base_revision:d.revision,current_item_id:d.local.current_item_id,changes:[]}:undefined)
 if(!b)return
 if(!existing&&finishing.value&&count.value===b.changes.length&&b.changes.every(a=>pending.value.some(x=>x.item_id===a.item_id&&x.value===a.value))){
  d.batch=b
  d.batch.submit=true
 }
 const submitNow=d.batch?.submit===true
 sending.value=true
 error.value=''
 persist()
 try{
  const payload=b.changes.map(a=>{
   const item=p.items.find(i=>i.id===a.item_id)!
   return {...a,value:item.kind==='多选'?(a.value?a.value.split(','):[]):wire(item.coding,a.value,d.base.answers.find(x=>x.item_id===a.item_id)!.value)}
  })
  const ack=await api(submitNow?'/api/submit':'/api/answers',submitNow?'POST':'PATCH',
    {base_revision:b.base_revision,current_item_id:b.current_item_id,request_id:b.request_id,changes:payload},undefined,p.session_tag)
  if(ack.receipt&&paper.value===p){received(ack.receipt);return}
  if(paper.value!==p)return
  for(const a of payload){
   if(a.value?.kind==='project'&&a.value.files.some((f:{file_id:string})=>!ack.confirmed_files?.[a.item_id]?.includes(f.file_id)))throw Error('文件未确认')
  }
  if(ack.request_id!==b.request_id||ack.revision!==b.base_revision+1)throw Error()
  if(p.attempt.revision>ack.revision){await latest();return}
  acknowledge(d,b,ack.revision)
  p.attempt.saved_at=ack.saved_at
  p.attempt.revision=ack.revision
  delay=1000
  persist()
 }catch(e){
  if(paper.value!==p)return
  if(e instanceof HttpError){
   if(e.status===401){invalid();return}
   if(e.status===409){
    finishing.value=false
    try{await latest();return}catch{ /* 断网后重试原批次 */ }
   }
   if(e.status===403){until=0;tick();void heartbeat();return}
   if(e.status===422||e.status===413){
    delete d.batch
    finishing.value=false
    // A rejected transaction did not advance the revision. Isolate its bad item.
    if(b.changes.length>1)single.value=true
    else if(b.changes.length===1)rejected.value[b.changes[0].item_id]=b.changes[0].value
    else {error.value='保存位置失败，请刷新核对。';persist();return}
    persist()
    window.setTimeout(flush,0)
    return
   }
  }
  error.value='保存失败，正在重试，请检查网络或联系教师。'
  const wait=Math.min(10000,delay+Math.random()*250)
  nextTry=performance.now()+wait
  delay=Math.min(10000,delay*2)
  clearTimeout(retry)
  retry=window.setTimeout(flush,wait+5)
  return
 }finally{sending.value=false}
 if(dirty.value||finishing.value)void flush()
}
const disconnected=ref(!navigator.onLine)
const clockText=computed(()=>String(Math.floor(seconds.value/60)).padStart(2,'0')+':'+String(seconds.value%60).padStart(2,'0'))
const connection=computed(()=>disconnected.value?'连接中断，请勿关闭页面':'已连接')
provide('examStatus',computed(()=>[clockText.value,connection.value,status.value,
 count.value?count.value+' 题未同步':'',plan.value.issues[0]?.message,warning.value].filter(Boolean).join('　')))
const filter=ref('全部'),collapsed=ref(false)
const cards=computed(()=>local.value?.answers.map((a,i)=>({
 a,i,done:answered(paper.value?.items[i].coding,a.value)
}))??[])
const completed=computed(()=>cards.value.filter(c=>c.done).length)
const shown=computed(()=>cards.value.filter(c=>filter.value==='全部'||(filter.value==='未答'?!c.done:c.a.flagged)))
const position=computed(()=>cards.value.findIndex(c=>c.a===current.value))
function jump(id:string){
 select(id)
 if(window.innerWidth<=850)collapsed.value=true
 void nextTick(()=>{
  window.scrollTo(0,0)
  const card=document.querySelector<HTMLElement>('.sheet button.active')
  const sheet=card?.closest<HTMLElement>('.sheet')
  if(card&&sheet&&(card.offsetTop<sheet.scrollTop||card.offsetTop+card.offsetHeight>sheet.scrollTop+sheet.clientHeight))
   sheet.scrollTop=card.offsetTop-sheet.clientHeight/2
 })
}
let beating=false
async function heartbeat(){
 if(state.value==='waiting'){void enter();return}
 if(state.value!=='exam'||beating)return
 beating=true
 const tag=paper.value!.session_tag
 try{
  const r=await api('/api/heartbeat','POST',{},undefined,tag)
  if(tag!==paper.value?.session_tag)return
  disconnected.value=false
  if(r.receipt){received(r.receipt);return}
  paper.value!.self_test=!!r.self_test
  configured.value=r.autosave??5
  calibrate(r.server_time,r.ends_at)
 }catch(e){
  if(tag===paper.value?.session_tag){
   if(e instanceof HttpError&&e.status===401)invalid()
   else disconnected.value=true
  }
 }
 finally{beating=false}
}
onMounted(()=>{
 void enter()
 setInterval(tick,250)
 setInterval(heartbeat,5000)
 window.addEventListener('beforeunload',e=>{
  if(state.value==='exam'&&dirty.value){e.preventDefault();e.returnValue=true}
 })
 window.addEventListener('offline',()=>disconnected.value=true)
 window.addEventListener('online',()=>{nextTry=0;void flush();void heartbeat()})
})
</script>

<template>
 <header class="student-head">
  <strong><span class="logo">考</span> {{state==='exam'?'#'+paper?.attempt.exam_id+' '+paper?.attempt.title:'机房考试'}}</strong>
  <template v-if="paper&&state==='exam'">
   <span>{{paper.attempt.class_name}}　{{paper.attempt.student_no}}　{{paper.attempt.name}}</span>
   <span class="clock" :class="{urgent:seconds<=300}"><small>剩余时间</small> {{clockText}}</span>
  </template>
  <span v-else>学生端</span>
 </header>
 <main :class="{student:true,answering:state==='exam'}">
  <form v-if="state==='login'" @submit.prevent="enter(true)">
   <section class="register">
    <div class="line"><h1>{{checkReceipt?'查询回执':'进入考试'}}</h1>
    <button class="alt" type="button" @click="checkReceipt=!checkReceipt;who.class_name='';error=''">{{checkReceipt?'返回考试登记':'查询已结束场次回执'}}</button></div>
    <label v-if="checkReceipt">场次编号<input type="number" min="1" required v-model.number="lookup"></label>
    <div v-else class="exam-choice"><label>考试场次<select v-model="who.exam_id" @change="who.class_name=''">
     <option v-for="e in exams" :key="e.id" :value="e.id">#{{e.id}} {{e.title}}</option>
     <option :value="0">恢复演练 · Java 基础样卷</option>
    </select></label>
    <button type="button" class="alt" @click="list(true)">刷新场次</button></div>
    <p v-if="chosen&&!checkReceipt">截止时间　{{new Date(chosen.ends_at*1000).toLocaleString('zh-CN')}}</p>
    <label v-if="chosen&&!checkReceipt">班级<select required v-model="who.class_name"><option value="">请选择</option><option v-for="c in chosen.classes" :key="c">{{c}}</option></select></label>
    <label v-else>班级<input required v-model.trim="who.class_name" maxlength="32"></label>
    <div class="identity"><label>学号<input required v-model.trim="who.student_no" maxlength="32"></label>
    <label>姓名<input required v-model.trim="who.name" maxlength="32"></label></div>
    <p v-if="error" class="warn" role="alert">{{error}}</p>
    <button class="enter" :disabled="busy">{{checkReceipt?'查询回执':'确认进入或恢复'}}</button>
    <p>{{!checkReceipt&&!chosen?'演练请使用模拟身份。':''}}换机后只能恢复教师机已确认的内容。</p>
    <a href="/browser">检查浏览器兼容性或下载免安装浏览器</a>
   </section>
  </form>
  <section v-else-if="state==='receipt'&&receipt">
   <h1>已交卷</h1><b>{{receipt.method}} · {{new Date(receipt.submitted*1000).toLocaleString('zh-CN')}}</b>
   <p>回执编号　{{receipt.number}}</p>
   <p v-if="unsynced" class="warn">存在未同步内容，收卷以教师机已确认版本为准。</p>
   <button @click="switchExam">返回场次</button>
  </section>
  <section v-else-if="state==='waiting'">
   <h2>等待教师批准换机 #{{waiting}}</h2>
   <p>请向教师出示申请编号。批准后自动恢复，申请 5 分钟内有效。</p>
   <p class="warn">{{error}}</p><button @click="enter()">检查进度</button>
  </section>
  <section v-else-if="state==='expired'">{{error}} <button @click="state='login';error=''">重新登记</button></section>
  <template v-else-if="state==='exam'&&local&&current&&item">
   <section class="sync-strip">
    <div class="line">
     <span class="network" :class="{lost:disconnected}">{{connection}}</span>
     <b role="status" :class="{warn:error||dirty}">{{status}} <span v-if="dirty"> · {{count}} 题未同步{{count?'':'（位置或确认待同步）'}}</span></b>
     <span class="cadence">自动保存约 {{interval}} 秒一次</span>
     <button class="alt" :disabled="sending||!dirty||!seconds" @click="nextTry=0;flush()">立即保存</button>
     <button :disabled="finishing||!seconds||!!conflict" @click="submit">{{finishing?'正在交卷…':'交卷'}}</button>
     <button class="alt" :disabled="!!dirty||sending||finishing" @click="switchExam">切换场次</button>
    </div>

    <div v-if="plan.issues.length" role="alert" class="warn">
     请修正后交卷，其他题将继续保存。
     <button class="alt" v-for="problem in plan.issues" :key="problem.id" @click="locate(problem)">{{problem.id}} · {{problem.message}}</button>
    </div>
    <p v-if="warning" class="warn">{{warning}}</p>
    <p v-if="!seconds" class="warn">时间已到，等待教师机确认收卷。未同步内容无法保存。</p>
   </section>
   <section v-if="conflict">
    <h2>答卷版本冲突</h2><p>请逐题比较。选择本页草稿会将整份草稿保存到教师机。</p>
    <div v-for="(a,i) in conflict.answers" :key="a.item_id">
     <b>{{a.item_id}} 教师机版本 {{a.flagged?'★':''}}</b><pre>{{a.value}}</pre>
     <b>本页草稿 {{local.answers[i].flagged?'★':''}}</b><pre>{{local.answers[i].value}}</pre>
    </div>
    <button @click="resolve(false)">采用教师机版本</button>　<button @click="resolve(true)">采用本页草稿</button>
   </section>
   <div v-else class="answer-layout" :class="{collapsed}" :inert="finishing||!seconds">
    <section class="sheet" v-show="!collapsed">
     <div class="line"><strong>答题卡</strong><span>已答 {{completed}} / {{cards.length}}</span></div>
     <progress :value="completed" :max="cards.length"></progress>
     <div class="filters"><button v-for="f in ['全部','未答','标记']" :key="f" :aria-pressed="filter===f" @click="filter=f">{{f}}</button></div>
     <nav aria-label="答题卡题号">
      <button v-for="{a,i,done} in shown" :key="a.item_id" :class="{done,active:a===current}"
       :aria-current="a===current?'step':undefined" :aria-label="(i+1)+' '+(done?'已答':'未答')+(a.flagged?' ★':'')"
       @click="jump(a.item_id)">{{i+1}}<span v-if="a.flagged">★</span></button>
     </nav>
     <p v-if="!shown.length">没有符合条件的题目</p>
     <small>深绿当前 · 浅绿已答 · ★ 标记</small>
    </section>
    <section class="question">
     <div class="line page-turn">
      <button class="alt" @click="collapsed=!collapsed">{{collapsed?'展开':'收起'}}答题卡</button>
      <span>第 {{position+1}} / {{cards.length}} 题</span>
      <button class="alt" :disabled="position<=0" @click="jump(cards[position-1].a.item_id)">上一题</button>
      <button class="alt" :disabled="position>=cards.length-1" @click="jump(cards[position+1].a.item_id)">下一题</button>
     </div>
    <div class="line"><h2>Q{{String(position+1).padStart(2,'0')}}　{{item.title}} {{item.points?item.points/100+' 分':''}}</h2>
     <button class="alt" :disabled="!seconds" @click="current.flagged=!current.flagged;edit();flush()">{{current.flagged?'取消标记':'☆ 标记本题'}}</button>
    </div>
    <p style="white-space:pre-wrap">{{item.prompt}}</p><pre v-if="item.example">{{item.example}}</pre>
    <CodeAnswer v-if="item.coding" :key="item.id" :local-enabled="paper?.self_test" :config="item.coding" :value="current.value" :base="draft!.base.answers.find(a=>a.item_id===item!.id)!.value" :locked="finishing||!seconds" @change="codeEdit"/>
    <div v-else-if="item.options?.length">
     <button v-for="(option,i) in item.options" :key="i" class="choice" :disabled="!seconds"
      :class="{alt:!current.value.split(',').includes(item.kind==='判断'?option:'ABCD'[i])}"
      :aria-pressed="current.value.split(',').includes(item.kind==='判断'?option:'ABCD'[i])"
      @click="choose(item.kind==='判断'?option:'ABCD'[i])">{{item.kind==='判断'?'':'ABCD'[i]+'. '}}{{option}}</button>
     <button class="alt" :disabled="!seconds" @click="choose('')">清空选择</button>
    </div>
    <input v-else-if="item.kind==='填空'" aria-label="答案" :readonly="!seconds" v-model="current.value" @input="edit" maxlength="60000">
    <textarea v-else :key="item.id" aria-label="答案" :readonly="!seconds" v-model="current.value" @input="edit" @keydown.tab.exact.prevent="tab" rows="13" maxlength="60000" spellcheck="false" placeholder="在此作答，支持 Tab 缩进"></textarea>
   </section>
   </div>
  </template>
  <p v-else>正在连接教师机…</p>
 </main>
</template>

<style scoped>
.student-head{background:#122f42;color:white;min-height:64px;padding:10px 3%;flex-wrap:nowrap}
.student-head strong{min-width:0;text-overflow:ellipsis;overflow:hidden;white-space:nowrap}
.student-head>span{white-space:nowrap}
.clock{color:#a5f3dd;display:flex;align-items:center;gap:12px}
.clock small{font:14px "Microsoft YaHei",sans-serif;color:white}
.clock.urgent{color:#ffc189}
.student{margin:4vh auto}
.student form{max-width:540px}
.register{padding:26px 32px;overflow:visible;box-shadow:0 12px 38px #1433450a}
.register h1{font-size:26px;margin:0}
.register .line button{color:#126657;background:transparent;padding:4px;margin:0}
.register label{margin:10px 0;font-size:15px;font-weight:600}
.register input,.register select{padding:9px 12px;font-weight:400;height:44px}
.register p{margin:6px 0;font-size:14px}
.exam-choice,.identity{display:grid;gap:14px;grid-template-columns:minmax(0,1fr) auto;align-items:end}
.exam-choice button{margin:0 0 10px;height:44px;padding:0 13px}
.identity{grid-template-columns:1fr 1fr}
.enter{width:100%;margin:10px 0;height:48px}
main.answering{width:96%;max-width:1750px;margin:0 auto 24px}
.answering section{border-radius:12px;padding:16px 20px}
.answering .sync-strip{position:sticky;top:64px;z-index:9;padding:10px 16px;margin-bottom:14px;border-radius:0 0 12px 12px;box-shadow:0 4px 12px #15314708;overflow:visible}
.sync-strip .line{justify-content:flex-start;gap:12px;font-size:14px}
.sync-strip b{letter-spacing:0}
.sync-strip button,.page-turn button,.question>.line button{font-size:14px;margin:0;padding:6px 14px}
.sync-strip .cadence{color:#526679;margin-right:auto}
.sync-strip p{margin:5px 0}
.network{font-weight:bold;color:#126657}
.network:before{content:'';display:inline-block;background:currentColor;border-radius:50%;width:8px;height:8px;margin-right:7px}
.lost{color:#ae360c}
.answer-layout{display:grid;grid-template-columns:248px minmax(0,1fr);gap:16px;align-items:start}
.answer-layout.collapsed{grid-template-columns:minmax(0,1fr)}
.sheet{position:sticky;top:138px;max-height:calc(100vh - 155px);font-size:14px}
.sheet strong{font-size:17px}
.sheet small{font-size:12px;letter-spacing:0;color:#516779}
progress{width:100%;height:7px;accent-color:#138571;display:block;margin:12px 0}
.filters{display:flex;background:#edf3f6;border-radius:8px;padding:3px;margin:12px 0}
.filters button{flex:1;background:none;color:#45596b;margin:0;padding:4px;font-size:14px}
.filters button[aria-pressed=true]{background:white;box-shadow:0 1px 4px #142e4222;color:#126657;font-weight:bold}
.sheet nav{display:grid;grid-template-columns:repeat(5,1fr);gap:7px;margin:14px 0}
.sheet nav button{position:relative;margin:0;min-width:0;height:35px;padding:0;background:#f1f5f8;color:#344b60;font:600 14px Arial;border-radius:7px}
.sheet nav button.done{background:#d3f1e8;color:#14594e}
.sheet nav button.active{background:#126657;color:white}
.sheet nav button:hover{outline:2px solid #47a391}
.sheet nav button span{position:absolute;top:-5px;right:-2px;color:#c67500;text-shadow:0 0 2px white}
.question{min-width:0;overflow-wrap:anywhere}
.page-turn{border-bottom:1px solid #dde6ec;padding-bottom:12px;margin-bottom:14px;gap:8px}
.page-turn span{margin-right:auto;font-size:14px;color:#526679}
.question h2{font-size:20px}
.question p{margin:10px 0;color:#203649}
.question :deep(.project){grid-template-columns:minmax(140px,20%) minmax(0,1fr)}
.question :deep(.editor-panel:not(:fullscreen) .codebox){height:clamp(285px,calc(100vh - 445px),650px)}
.question :deep(.project aside button){line-height:1.4}
.question :deep(.tools){margin:6px 0}
.question :deep(.tools button){margin:0}
.question :deep(.project button){margin-top:4px}
@media(max-width:1150px){
 .answer-layout{grid-template-columns:210px minmax(0,1fr);gap:10px}
 .answering section{padding:12px}
 .sheet nav{gap:4px}
 .sheet nav button{height:32px}
 .sync-strip .line{gap:8px}
}
@media(max-width:850px){
 .student-head>span:not(.clock),.clock small{display:none}
 .answer-layout{display:block}
 .sheet{position:static;max-height:225px}
 .sheet nav{grid-template-columns:repeat(auto-fill,minmax(36px,1fr))}
 .register{padding:18px}
 .sync-strip .line{font-size:12px}
 .sync-strip button{padding:5px 8px}
 .answering .sync-strip{max-height:32vh;overflow:auto}
 .student-head strong{font-size:16px}
 .question :deep(.project){display:block}
}
</style>
