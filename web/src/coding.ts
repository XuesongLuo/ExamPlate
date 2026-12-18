export type SourceFile={file_id:string,path:string,source:string,editable:boolean,default_open:boolean}
export type Rule={name:string,points:number,guide:string,public:boolean}
export type Code={mode:string,language:string,version:string,template:string,input:string,output:string,example:string,files:SourceFile[],rubric:Rule[],dimensions?:Rule[]}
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
