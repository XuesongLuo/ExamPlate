<script setup lang="ts">
import {ref,onMounted,computed} from 'vue'
import type {Code} from './coding'
type Item={code:string,course:string,kind:string,prompt:string,options:string[],points:number,answer:string,analysis:string,coding?:Code}
const props=defineProps<{title:string,items:Item[],rules?:{kind:string,points:number,count:number}[]}>()
defineEmits<{close:[]}>()
const dialog=ref<HTMLDialogElement>()
const reveal=ref(false)
const ordered=computed(()=>props.rules?.flatMap(r=>props.items.filter(q=>q.kind===r.kind&&q.points===r.points))??props.items)
const total=computed(()=>props.items.reduce((sum,q)=>sum+q.points,0)/100)
onMounted(()=>dialog.value?.showModal())
</script>
<template>
 <dialog ref="dialog" aria-labelledby="detail-title" @close="$emit('close')">
  <div class="bar">
   <div class="line"><h2 id="detail-title">{{title}}</h2><button class="alt" @click="dialog?.close()">关闭</button></div>
   <div class="line">
    <template v-if="rules">
     <b>随机卷 · 候选 {{items.length}} 题 · 每人 {{rules.reduce((n,r)=>n+r.count,0)}} 题 · 总分 {{rules.reduce((n,r)=>n+r.points*r.count,0)/100}}</b>
     <span v-for="r in rules" :key="r.kind+r.points">{{r.kind}} {{r.points/100}} 分 × {{r.count}}</span>
    </template>
    <b v-else>{{items.length}} 题 · 总分 {{total}}</b>
    <label><input type="checkbox" v-model="reveal">显示答案、解析和评分细则</label>
    <slot/>
   </div>
  </div>
  <article v-for="(q,i) in ordered" :key="q.code">
   <div class="line"><strong>{{i+1}}. {{q.kind}} · {{q.points/100}} 分</strong><span>{{q.course}} · {{q.code}}</span></div>
   <p>{{q.prompt}}</p>
   <p v-if="q.kind==='判断'">对　/　错</p>
   <ol type="A" v-else-if="q.options.some(Boolean)"><li v-for="(v,j) in q.options" :key="j">{{v}}</li></ol>
   <template v-if="q.coding">
    <b>{{q.coding.mode}} · {{q.coding.language}} {{q.coding.version}}</b>
    <p v-if="q.coding.input">输入　{{q.coding.input}}</p>
    <p v-if="q.coding.output">输出　{{q.coding.output}}</p>
    <pre v-if="q.coding.example">{{q.coding.example}}</pre>
    <pre v-if="q.coding.template">{{q.coding.template}}</pre>
    <details v-for="f in q.coding.files" :key="f.path">
     <summary>{{f.path}} · {{f.editable?'可编辑':'只读'}}{{f.default_open?' · 默认打开':''}}</summary>
     <pre>{{f.source}}</pre>
    </details>
   </template>
   <div v-if="reveal" class="solution">
    <p>参考答案　{{q.answer||'未填写'}}</p><p>解析　{{q.analysis||'未填写'}}</p>
    <p v-for="(rule,j) in q.coding?.rubric" :key="j">{{rule.name}} · {{rule.points/100}} 分　{{rule.guide}}</p>
   </div>
  </article>
 </dialog>
</template>
<style scoped>
dialog{width:min(900px,94vw);max-height:86vh;padding:0;border:0;border-radius:16px;color:inherit;overflow-wrap:anywhere}
dialog::backdrop{background:#122f4288}
.bar{position:sticky;top:0;background:#fff;padding:14px 24px;border-bottom:1px solid #d5e3e8}
.bar h2{font-size:20px;flex:1;min-width:0}
.bar button,.bar :slotted(button){margin:0;padding:7px 14px;font-size:14px}
label{margin:0;font-size:14px}
article{padding:20px 24px;border-bottom:1px solid #dae5eb}
article strong{font-size:17px}
article span{font-size:14px;color:#516678}
p,li{white-space:pre-wrap;color:inherit;margin:8px 0}
summary{cursor:pointer;padding:5px 0}
.solution{padding:6px 16px;background:#eaf7f3;border-radius:8px;margin-top:12px}
</style>
