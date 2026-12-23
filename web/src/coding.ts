export type SourceFile={file_id:string,path:string,source:string,editable:boolean,default_open:boolean}
export type Rule={name:string,points:number,guide:string,public:boolean}
export type Code={mode:string,language:string,version:string,template:string,input:string,output:string,example:string,files:SourceFile[],rubric:Rule[],dimensions?:Rule[],samples?:{input:string,expected:string}[],contract_test?:{rules:string[],target:string,filename:string,source:string}}
export type Project={kind:'project',active_file_id:string,open_file_ids:string[],files:{file_id:string,source:string}[]}
export function blankCode():Code{
 return {mode:'独立编程',language:'Java',version:'',template:'',input:'',output:'',example:'',files:[],rubric:[]}
}
export function initial(c?:Code){
 if(!c)return ''
 if(c.mode==='程序补全')return '{}'
 if(c.mode!=='多文件项目')return c.template
 const id=c.files.find(f=>f.default_open)!.file_id
 return JSON.stringify({kind:'project',active_file_id:id,open_file_ids:[id],files:[]})
}
export function answered(c:Code|undefined,value:string){
 if(!c)return !!value
 if(c.mode==='程序补全')return Object.values(JSON.parse(value)).some(Boolean)
 if(c.mode!=='多文件项目')return value!==c.template
 return (JSON.parse(value) as Project).files.some(f=>c.files.find(o=>o.file_id===f.file_id)?.source!==f.source)
}
export function wire(c:Code|undefined,value:string,base:string){
 if(c?.mode==='程序补全')return JSON.parse(value)
 if(c?.mode!=='多文件项目')return value
 const before:Project=JSON.parse(base),now:Project=JSON.parse(value)
 return {...now,files:now.files.filter(f=>before.files.find(b=>b.file_id===f.file_id)?.source!==f.source)}
}
export function filled(c:Code,value:string){
 if(c.mode!=='程序补全')return value
 const pieces=JSON.parse(value)
 return c.template.replace(/\{\{(blank_\d+)\}\}/g,(_,key)=>pieces[key]??'')
}


const encoder=new TextEncoder()
const bytes=(value:string)=>encoder.encode(value).byteLength
// Leave space for request metadata below the server's 8 MiB JSON limit.
const budget=8*1024*1024-4096
type Pending={item_id:string,value:string,flagged:boolean}
export function planSave(pending:Pending[],items:{id:string,coding?:Code}[],base:Pending[]){
 const issues:{id:string,message:string,file?:string}[]=[]
 const eligible:Pending[]=[]
 let remaining=budget
 for(const a of pending){
  const id=a.item_id,c=items.find(i=>i.id===id)?.coding
  const before=base.find(x=>x.item_id===id)!.value
  const data=wire(c,a.value,before)
  const oversized=(text:string)=>bytes(text)>262144
  if(c?.mode==='多文件项目'){
   const bad=(data as Project).files.find(f=>oversized(f.source))
   if(bad){
    issues.push({id,file:bad.file_id,message:c.files.find(f=>f.file_id===bad.file_id)!.path+' 超过 256 KiB'})
    continue
   }
  }else if(c?.mode==='程序补全'){
   const bad=Object.entries(data as Record<string,string>).find(([,text])=>oversized(text))
   if(bad){issues.push({id,message:bad[0]+' 超过 256 KiB'});continue}
  }else if(oversized(a.value)){issues.push({id,message:'答案超过 256 KiB'});continue}
  const size=bytes(JSON.stringify({...a,value:data}))+1
  if(size>budget&&c?.mode==='多文件项目'){
   // Cap only the transmitted delta. The base must represent exactly the
   // files the server acknowledged, leaving all later edits dirty.
   if(eligible.length)continue
   const project=data as Project
   let room=budget-bytes(JSON.stringify({...a,value:{...project,files:[]}}))-1
   const merged=new Map((JSON.parse(before) as Project).files.map(f=>[f.file_id,f]))
   for(const f of project.files){
    room-=bytes(JSON.stringify(f))+1
    if(room<0)break
    merged.set(f.file_id,f)
   }
   eligible.push({...a,value:JSON.stringify({...project,files:[...merged.values()]})})
   remaining=0
  }else if(size>budget){
   issues.push({id,message:'本题修改量超过单次保存上限，请减少内容'})
  }else if(size<=remaining&&eligible.length<5){
   eligible.push(a)
   remaining-=size
  }
 }
 return {issues,eligible}
}
