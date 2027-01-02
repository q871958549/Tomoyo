// Build-time verified synchronous RFC 1951 raw-deflate inline script packer.
// Uses only ES2022 + DOM primitives available in WebView2, WebKitGTK 4.1, WKWebView, and happy-dom.
import vm from 'node:vm';
import zlib from 'node:zlib';

const MIN_PACK_BYTES = 24_576;

// Compact synchronous RFC 1951 inflate (stored + fixed Huffman + dynamic Huffman).
// Pre-sizes output Uint8Array to exact uncompressed byte length `N`.
const INFLATE_FN_SRC = `function _inf(b64,n){
const bin=atob(b64),src=new Uint8Array(bin.length);
for(let i=0;i<bin.length;i++)src[i]=bin.charCodeAt(i);
const out=new Uint8Array(n);
let sp=0,bb=0,bc=0,op=0;
const bits=k=>{while(bc<k){bb|=(src[sp++]||0)<<bc;bc+=8;}const v=bb&((1<<k)-1);bb>>>=k;bc-=k;return v;};
const mkT=lens=>{
let max=0;for(let i=0;i<lens.length;i++)if(lens[i]>max)max=lens[i];
if(!max)return[new Int32Array(1),0];
const cnt=new Uint16Array(max+1);
for(let i=0;i<lens.length;i++)if(lens[i])cnt[lens[i]]++;
const offs=new Uint16Array(max+1);
for(let i=1,cd=0;i<=max;i++){cd=(cd+cnt[i-1])<<1;offs[i]=cd;}
const tab=new Int32Array(1<<max).fill(-1);
for(let s=0;s<lens.length;s++){
const l=lens[s];if(!l)continue;
let c=offs[l]++,r=0;
for(let j=0;j<l;j++){r=(r<<1)|(c&1);c>>>=1;}
const step=1<<l,val=(s<<5)|l;
for(let j=r;j<tab.length;j+=step)tab[j]=val;
}
return[tab,max];
};
const dec=t=>{
const tab=t[0],m=t[1];
while(bc<m&&sp<src.length){bb|=src[sp++]<<bc;bc+=8;}
const e=tab[bb&((1<<m)-1)],l=e&31;
if(e<0||!l)throw Error("inf");
bb>>>=l;bc-=l;return e>>>5;
};
const LB=[3,4,5,6,7,8,9,10,11,13,15,17,19,23,27,31,35,43,51,59,67,83,99,115,131,163,195,227,258];
const LE=[0,0,0,0,0,0,0,0,1,1,1,1,2,2,2,2,3,3,3,3,4,4,4,4,5,5,5,5,0];
const DB=[1,2,3,4,5,7,9,13,17,25,33,49,65,97,129,193,257,385,513,769,1025,1537,2049,3073,4097,6145,8193,12289,16385,24577];
const DE=[0,0,0,0,1,1,2,2,3,3,4,4,5,5,6,6,7,7,8,8,9,9,10,10,11,11,12,12,13,13];
const CLO=[16,17,18,0,8,7,9,6,10,5,11,4,12,3,13,2,14,1,15];
let fin=0;
while(!fin){
fin=bits(1);const bt=bits(2);
if(bt===0){
bc=0;bb=0;const len=src[sp]|(src[sp+1]<<8);sp+=4;
out.set(src.subarray(sp,sp+len),op);sp+=len;op+=len;
}else{
let lt,dt;
if(bt===1){
const ll=new Uint8Array(288),dl=new Uint8Array(32);
for(let i=0;i<=143;i++)ll[i]=8;
for(let i=144;i<=255;i++)ll[i]=9;
for(let i=256;i<=279;i++)ll[i]=7;
for(let i=280;i<=287;i++)ll[i]=8;
dl.fill(5);lt=mkT(ll);dt=mkT(dl);
}else if(bt===2){
const hl=bits(5)+257,hd=bits(5)+1,hc=bits(4)+4;
const cl=new Uint8Array(19);
for(let i=0;i<hc;i++)cl[CLO[i]]=bits(3);
const ct=mkT(cl),ls=new Uint8Array(hl+hd);
let i=0;
while(i<hl+hd){
const s=dec(ct);
if(s<16)ls[i++]=s;
else if(s===16){const r=bits(2)+3,v=ls[i-1];for(let j=0;j<r;j++)ls[i++]=v;}
else if(s===17){const r=bits(3)+3;i+=r;}
else{const r=bits(7)+11;i+=r;}
}
lt=mkT(ls.subarray(0,hl));dt=mkT(ls.subarray(hl));
}else throw Error("bt");
for(;;){
const s=dec(lt);
if(s<256)out[op++]=s;
else if(s===256)break;
else{
const li=s-257,len=LB[li]+bits(LE[li]);
const di=dec(dt),dist=DB[di]+bits(DE[di]);
for(let k=0;k<len;k++){out[op]=out[op-dist];op++;}
}
}
}
}
return new TextDecoder().decode(op===n?out:out.subarray(0,op));
}`.replace(/\n/g, '');

export function packInlineScript(js) {
  const buf = Buffer.from(js, 'utf8');
  if (buf.length < MIN_PACK_BYTES) return js;

  const deflated = zlib.deflateRawSync(buf, { level: 9 });
  const b64 = deflated.toString('base64');
  // Do not inflate if compression does not meaningfully shrink the script.
  if (b64.length + INFLATE_FN_SRC.length + 64 >= buf.length) return js;

  // Mandatory build-time bit-exact verification inside an isolated VM context.
  const decoded = vm.runInNewContext(
    `(${INFLATE_FN_SRC})(${JSON.stringify(b64)},${buf.length})`,
    {
      Uint8Array,
      Uint16Array,
      Int32Array,
      TextDecoder,
      atob: (s) => Buffer.from(s, 'base64').toString('binary'),
    },
  );
  if (decoded !== js) {
    throw new Error(`deflate_inline bit-exact check failed (got ${decoded.length} chars, expected ${js.length})`);
  }

  return `!function(){${INFLATE_FN_SRC};(0,eval)(_inf("${b64}",${buf.length}))}();`;
}
