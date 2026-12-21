<script setup lang="ts">
import {ref,computed,onMounted} from 'vue'
import {api} from './api'
const props=defineProps<{csrf:string}>()
type Exam={id:number,title:string,status:string}
type Receipt={id:number,name:string,class_name:string,student_no:string,number:string,method:string}
const exams=ref<Exam[]>([]),id=ref(0),busy=ref(false),error=ref(''),target=ref('')
const data=ref<{status:string,registered:number,papers:Receipt[]}>()
const url=computed(()=>'/admin/api/exams/'+id.value)
async function load(){
 busy.value=true
 error.value=target.value=''
 data.value=undefined
 try{
  exams.value=(await api('/admin/api/sample/monitor')).exams.filter((e:Exam)=>['running','ended'].includes(e.status))
  if(!exams.value.some(e=>e.id===id.value))id.value=exams.value[0]?.id??0
  if(id.value)data.value=await api(url.value+'/collection')
 }catch(e){error.value=String(e)}
 finally{busy.value=false}
}
async function pack(){
 if(!confirm('考试包含全部班级的答卷、参考答案和评分细则，未加密。请仅交给负责阅卷的教师。继续导出？'))return
 busy.value=true
 target.value=error.value=''
 try{target.value=(await api(url.value+'/examzip','POST',{},props.csrf,undefined,180000)).target}
 catch(e){error.value=String(e)}
 finally{busy.value=false}
}
onMounted(load)
</script>
<template>
 <h1>收卷与导出</h1>
 <section>
  <nav>
   <select v-if="exams.length" v-model="id" aria-label="收卷场次" :disabled="busy" @change="load">
    <option v-for="e in exams" :key="e.id" :value="e.id">#{{e.id}} {{e.title}}</option>
   </select>
   <button class="alt" :disabled="busy" @click="load">重新读取</button>
  </nav>
  <p role="alert" class="warn" v-if="error">{{error}}</p>
  <p v-else-if="!id&&!busy">暂无已开考场次。</p>
  <template v-if="data">
   <h2>已收 {{data.papers.length}} 份 · 登记 {{data.registered}} 人</h2>
   <p v-if="data.status!=='ended'">考试进行中。请在监考页结束考试，再重新读取并导出。</p>
   <template v-else-if="data.papers.length">
    <nav>
     <button :disabled="busy" @click="pack">导出 ExamJudge 考试包</button>
     <a :href="url+'/archive'">下载全场答卷 ZIP</a>
    </nav>
    <p>将 .examzip 文件导入 ExamJudge，系统会自动批改客观题。请在同一份档案中完成阅卷并导出成绩。</p>
    <p>普通 ZIP 仅供归档，按班级和学生整理，包含个人试卷、原始作答、源码及回执。</p>
    <p v-if="target" role="status" style="overflow-wrap:anywhere">考试包已校验并保存到 {{target}}</p>
   </template>
   <table v-if="data.papers.length">
    <thead><tr><th>班级</th><th>学号</th><th>姓名</th><th>交卷方式</th><th>回执</th><th>原始答卷</th></tr></thead>
    <tbody><tr v-for="p in data.papers" :key="p.id"><td>{{p.class_name}}</td><td>{{p.student_no}}</td><td>{{p.name}}</td><td>{{p.method}}</td><td>{{p.number}}</td><td><a :href="'/admin/api/attempts/'+p.id+'/archive'">个人答卷 ZIP</a></td></tr></tbody>
   </table>
  </template>
 </section>
</template>
