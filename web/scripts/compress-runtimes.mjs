import {readdirSync,readFileSync,writeFileSync,unlinkSync} from 'node:fs'
import {gzipSync} from 'node:zlib'
const assets='dist/assets/'
const files=readdirSync(assets).filter(name=>/\.(bin|wasm)$/.test(name))
if(files.length!==6)throw Error('Missing offline runtime assets')
for(const name of files){
 const path=assets+name
 const packed=gzipSync(readFileSync(path),{level:9})
 writeFileSync(path+'.gz',packed)
 unlinkSync(path)
 console.log(name,packed.length)
}
