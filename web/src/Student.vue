<script setup lang="ts">
import {ref,computed,onMounted} from 'vue'
import CodeAnswer from './CodeAnswer.vue'
import {initial,wire,answered,type Code} from './coding'
import {api,HttpError,randomId,time} from './api'
import {cache,prepare,changes,acknowledge,type Draft,type Sheet,type Answer} from './draft'
type Item={coding?:Code,id:string,title:string,prompt:string,example?:string,kind?:string,options?:string[],points?:number}
type Paper={attempt:{title:string,id:number,exam_id:number,student_no:string,name:string,class_name:string,revision:number,saved_at:number|null,current_item_id:string,ends_at:number},session_tag:string,server_time:number,items:Item[],answers:Answer[]}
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
const count=computed(()=>draft.value?changes(draft.value.base,draft.value.local).length:0)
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
  configured.value=data.autosave??5
  due=Infinity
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
 const b=prepare(d)??(finishing.value?{request_id:randomId(),base_revision:d.revision,current_item_id:d.local.current_item_id,changes:[]}:undefined)
 if(!b)return
 if(!existing&&finishing.value&&count.value<=b.changes.length){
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
    error.value='内容过长或格式错误，请修改后重试。'
    persist()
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
let beating=false
async function heartbeat(){
 if(state.value==='waiting'){void enter();return}
 if(state.value!=='exam'||beating)return
 beating=true
 const tag=paper.value!.session_tag
 try{
  const r=await api('/api/heartbeat','POST',{},undefined,tag)
  if(tag!==paper.value?.session_tag)return
  if(r.receipt){received(r.receipt);return}
  configured.value=r.autosave??5
  calibrate(r.server_time,r.ends_at)
 }catch(e){if(tag===paper.value?.session_tag&&e instanceof HttpError&&e.status===401)invalid()}
 finally{beating=false}
}
onMounted(()=>{
 void enter()
 setInterval(tick,250)
 setInterval(heartbeat,5000)
 window.addEventListener('online',()=>{nextTry=0;void flush();void heartbeat()})
})
</script>

<template>
 <header>
  <strong><span class="logo">考</span> {{state==='exam'?'#'+paper?.attempt.exam_id+' '+paper?.attempt.title:'机房考试'}}</strong>
  <template v-if="paper&&state==='exam'">
   <span>{{paper.attempt.class_name}}　{{paper.attempt.student_no}}　{{paper.attempt.name}}</span>
   <span class="clock">{{String(Math.floor(seconds/60)).padStart(2,'0')}}:{{String(seconds%60).padStart(2,'0')}}</span>
  </template>
  <span v-else>学生端</span>
 </header>
 <main>
  <form v-if="state==='login'" @submit.prevent="enter(true)">
   <small>学生端　/　考试登记</small>
   <h1>进入考试</h1>
   <section>
    <button class="alt" type="button" @click="checkReceipt=!checkReceipt;who.class_name='';error=''">{{checkReceipt?'返回考试登记':'查询已结束场次回执'}}</button>
    <label v-if="checkReceipt">场次编号<input type="number" min="1" required v-model.number="lookup"></label>
    <label v-else>考试场次<select v-model="who.exam_id" @change="who.class_name=''">
     <option v-for="e in exams" :key="e.id" :value="e.id">#{{e.id}} {{e.title}}</option>
     <option :value="0">恢复演练 · Java 基础样卷</option>
    </select></label>
    <button v-if="!checkReceipt" type="button" class="alt" @click="list(true)">刷新场次</button>
    <p v-if="chosen&&!checkReceipt">截止时间　{{new Date(chosen.ends_at*1000).toLocaleString('zh-CN')}}</p>
    <label v-if="chosen&&!checkReceipt">班级<select required v-model="who.class_name"><option value="">请选择</option><option v-for="c in chosen.classes" :key="c">{{c}}</option></select></label>
    <label v-else>班级<input required v-model.trim="who.class_name" maxlength="32"></label>
    <label>学号<input required v-model.trim="who.student_no" maxlength="32"></label>
    <label>姓名<input required v-model.trim="who.name" maxlength="32"></label>
    <p class="warn">{{error}}</p>
    <button :disabled="busy">{{checkReceipt?'查询回执':'确认进入或恢复'}}</button>
    <p>请使用模拟身份。重启还原后只能恢复教师机已确认的内容。</p>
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
   <section>
    <div class="line">
     <b :class="{warn:error||dirty}">{{status}} <span v-if="dirty"> · {{count}} 题未同步{{count?'':'（位置或确认待同步）'}}</span></b>
     <span>自动保存约 {{interval}} 秒一次</span>
     <button class="alt" :disabled="sending||!dirty||!seconds" @click="nextTry=0;flush()">立即保存</button>
     <button :disabled="finishing||!seconds||!!conflict" @click="submit">{{finishing?'正在交卷…':'交卷'}}</button>
     <button class="alt" :disabled="!!dirty||sending||finishing" @click="switchExam">切换场次</button>
    </div>
    <p>仅教师机已确认的内容可在还原后恢复。断网期间请勿关闭页面。</p>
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
   <section v-else :inert="finishing||!seconds">
    <nav><button v-for="(a,i) in local.answers" :key="a.item_id" :class="{alt:a!==current}" @click="select(a.item_id)">{{i+1}}　{{answered(paper?.items[i].coding,a.value)?'已答':'未答'}} {{a.flagged?'★':''}}</button></nav>
    <div class="line"><h2>{{item.id}}　{{item.title}} {{item.points?item.points/100+' 分':''}}</h2>
     <button class="alt" :disabled="!seconds" @click="current.flagged=!current.flagged;edit();flush()">{{current.flagged?'取消标记':'☆ 标记本题'}}</button>
    </div>
    <p style="white-space:pre-wrap">{{item.prompt}}</p><pre v-if="item.example">{{item.example}}</pre>
    <CodeAnswer v-if="item.coding" :key="item.id" :config="item.coding" :value="current.value" :base="draft!.base.answers.find(a=>a.item_id===item!.id)!.value" :locked="finishing||!seconds" @change="codeEdit"/>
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
  </template>
  <p v-else>正在连接教师机…</p>
 </main>
</template>
