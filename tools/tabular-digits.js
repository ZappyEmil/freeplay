// Barlow with tabular figures by default: points the digit code points at the font's own tnum glyphs.
const fs=require("fs");const [,,src,dst]=process.argv;const b=fs.readFileSync(src);
const n=b.readUInt16BE(4),T={};for(let i=0;i<n;i++){const o=12+i*16;T[b.toString("latin1",o,o+4)]={o:b.readUInt32BE(o+8),l:b.readUInt32BE(o+12)}}
const c=T.cmap.o;let s=0;for(let i=0;i<b.readUInt16BE(c+2);i++){const o=c+b.readUInt32BE(c+4+i*8+4);if(b.readUInt16BE(o)==4)s=o}
const sc=b.readUInt16BE(s+6)/2,map=new Map();
for(let i=0;i<sc;i++){const e=b.readUInt16BE(s+14+i*2),st=b.readUInt16BE(s+16+sc*2+i*2),d=b.readUInt16BE(s+16+sc*4+i*2),ro=s+16+sc*6+i*2,r=b.readUInt16BE(ro);
 for(let ch=st;ch<=e&&ch<65535;ch++){let g=r?b.readUInt16BE(ro+r+(ch-st)*2):ch;if(r&&!g)continue;g=(g+d)&65535;if(g)map.set(ch,g)}}
const G=T.GSUB.o,fl=G+b.readUInt16BE(G+6),ll=G+b.readUInt16BE(G+8),sub=new Map();
const cov=o=>{const f=b.readUInt16BE(o),k=b.readUInt16BE(o+2),r=[];if(f==1)for(let i=0;i<k;i++)r.push(b.readUInt16BE(o+4+i*2));else for(let i=0;i<k;i++)for(let g=b.readUInt16BE(o+4+i*6);g<=b.readUInt16BE(o+6+i*6);g++)r.push(g);return r};
for(let i=0;i<b.readUInt16BE(fl);i++){if(b.toString("latin1",fl+2+i*6,fl+6+i*6)!="tnum")continue;const f=fl+b.readUInt16BE(fl+6+i*6);
 for(let j=0;j<b.readUInt16BE(f+2);j++){const L=ll+b.readUInt16BE(ll+2+b.readUInt16BE(f+4+j*2)*2);let ty=b.readUInt16BE(L);for(let k=0;k<b.readUInt16BE(L+4);k++){let S=L+b.readUInt16BE(L+6+k*2);let t=ty;if(t==7){t=b.readUInt16BE(S+2);S+=b.readUInt32BE(S+4)}
  if(t!=1)continue;const cs=cov(S+b.readUInt16BE(S+2));cs.forEach((g,x)=>sub.set(g,b.readUInt16BE(S)==1?(g+b.readInt16BE(S+4))&65535:b.readUInt16BE(S+6+x*2)))}}}
let hit=0;for(let ch=48;ch<58;ch++){const g=map.get(ch);if(sub.has(g)){map.set(ch,sub.get(g));hit++}}
const ks=[...map.keys()].sort((a,b)=>a-b),gr=[];for(const k of ks){const g=map.get(k),l=gr[gr.length-1];if(l&&l[1]+1==k&&l[2]+(k-l[0])==g)l[1]=k;else gr.push([k,k,g])}
const t=Buffer.alloc(12+16+gr.length*12);t.writeUInt16BE(0,0);t.writeUInt16BE(1,2);t.writeUInt16BE(3,4);t.writeUInt16BE(10,6);t.writeUInt32BE(12,8);t.writeUInt16BE(12,12);t.writeUInt32BE(16+gr.length*12,16);t.writeUInt32BE(gr.length,24);gr.forEach((g,i)=>g.forEach((v,j)=>t.writeUInt32BE(v,28+i*12+j*4)));
const keep=Object.keys(T).filter(k=>!["DSIG"].includes(k)).sort(),out=[];let off=12+keep.length*16;const h=Buffer.alloc(off);b.copy(h,0,0,4);const p=Math.floor(Math.log2(keep.length));h.writeUInt16BE(keep.length,4);h.writeUInt16BE(16<<p,6);h.writeUInt16BE(p,8);h.writeUInt16BE(keep.length*16-(16<<p),10);
const sum=x=>{let s=0;for(let i=0;i<x.length;i+=4)s=(s+x.readUInt32BE(i))>>>0;return s};
keep.forEach((k,i)=>{let d=k=="cmap"?t:Buffer.from(b.subarray(T[k].o,T[k].o+T[k].l));const len=d.length;if(k=="head")d.writeUInt32BE(0,8);d=Buffer.concat([d,Buffer.alloc((4-len%4)%4)]);h.write(k,12+i*16,"latin1");h.writeUInt32BE(sum(d),16+i*16);h.writeUInt32BE(off,20+i*16);h.writeUInt32BE(len,24+i*16);off+=d.length;out.push(d)});
const all=Buffer.concat([h,...out]);let ho=12+keep.length*16;for(let i=0;i<keep.length;i++){if(keep[i]=="head")all.writeUInt32BE((0xB1B0AFBA-sum(all))>>>0,ho+8);ho+=out[i].length}
fs.writeFileSync(dst,all);const w=g=>b.readUInt16BE(T.hmtx.o+Math.min(g,b.readUInt16BE(T.hhea.o+34)-1)*4);console.log(dst.split(/[\\/]/).pop(),hit,"digits remapped, widths",[..."0123456789"].map(x=>w(map.get(x.charCodeAt(0)))).join(" "),all.length)
