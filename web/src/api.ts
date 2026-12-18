export class HttpError extends Error {
  constructor(public status:number,message:string){ super(message) }
}
export async function api(path:string, method='GET', body?:unknown, csrf?:string,tag?:string,timeout=8000){
  const response=await fetch(path,{method,cache:'no-store',signal:AbortSignal.timeout(timeout),
    headers:{'Content-Type':'application/json',...(csrf?{'X-CSRF-Token':csrf}:{}),...(tag?{'X-Session-Tag':tag}:{})},
    body:JSON.stringify(body)})
  const data=await response.json().catch(()=>null)
  if(!response.ok) throw new HttpError(response.status,data?.message || '请求失败，请检查输入长度或联系教师')
  if(!data) throw Error('无效响应')
  return data
}
export function time(t:number|null){
  return t?new Date(t*1000).toLocaleTimeString('zh-CN',{hour12:false}):'暂无'
}
export function randomId(){
  return Array.from(crypto.getRandomValues(new Uint8Array(16)),v=>v.toString(16).padStart(2,'0')).join('')
}
