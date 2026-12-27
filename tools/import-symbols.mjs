// SPDX-License-Identifier: GPL-3.0-only
// One-time conversion of the upstream base91/varint outlines. No runtime JS.
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
const root=process.argv[2];
if (!root) throw Error("Usage: node tools/import-symbols.mjs <miuix checkout>");
const dir=join(root,"miuix-icons-symbol/src/commonMain/kotlin/top/yukonga/miuix/kmp/icon/symbol");
const alphabet="!#%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[]^_`abcdefghijklmnopqrstuvwxyz{|}~";
function decode(text) {
    let word=0, bits=0, low=-1;
    const bytes=[];
    for(const ch of text) {
        const d=alphabet.indexOf(ch);
        if(d<0) throw Error("Unknown symbol encoding");
        if(low<0) {low=d; continue;}
        const v=low+d*91;
        word|=v<<bits;
        bits+=(v&8191)>88 ? 13 : 14;
        while(bits>7) {bytes.push(word&255); word>>>=8; bits-=8;}
        low=-1;
    }
    if(low>=0) bytes.push((word | low<<bits)&255);
    return bytes;
}
const data=[], entries=[];
function i16(n) {
    if (n<-32768||n>32767) throw Error("Coordinate out of range");
    data.push(n&255,(n>>8)&255);
}
for(const file of readdirSync(dir).filter(f=>f.endsWith(".kt")).sort()) {
    const text=readFileSync(join(dir,file),"utf8");
    const [,name]=text.match(/val MiuixIcons.Symbol\.(\w+):/);
    const bytes=decode(text.match(/encodedData = "([^"]+)"/)[1]);
    const metric=(field,fallback=0)=> Number(text.match(new RegExp(field+" = (-?[0-9]+)"))?.[1]??fallback);
    const color=text.match(/defaultColor = Color\(0x(\w+)\)/)?.[1]??"0";
    const category=text.match(/category = SymbolCategory\.(\w+)/)[1];
    entries.push('    ('+name+', '+data.length+', "'+category+'", 0x'+color+'),');
    let p=0;
    function uint() {
        let n=0, s=0;
        for (;;) {
            if(p>=bytes.length||s>=32) throw Error("Invalid varint");
            const x=bytes[p++]; n|=(x&127)<<s;
            if(x<128)return n;
            s+=7;
        }
    }
    const int=()=>{const n=uint();return (n>>>1)^-(n&1)};
    const count=uint(), len=uint(), ends=[];
    for(let i=0;i<count;i++) ends.push((ends[i-1]??0)+uint());
    if(ends.at(-1)!==len)throw Error(file);
    const flags=bytes.slice(p,p+Math.ceil(len/8)); p+=flags.length;
    let x=0,y=0;
    const pts=Array.from({length:len},()=>[x+=int(),y+=int()]);
    for(let master=0;master<2;master++)for(const pt of pts)pt.push(int(),int());
    if(p!==bytes.length)throw Error("Trailing data in "+file);
    i16(metric("advanceWidth",1330));i16(metric("advanceWidthDeltaMin"));i16(metric("advanceWidthDeltaMax"));
    i16(count);ends.forEach(i16);
    pts.forEach((pt,i)=>{data.push((flags[i>>3]>>(i&7))&1);pt.forEach(i16)});
}
writeFileSync("src/symbols/outlines.bin",Buffer.from(data));
writeFileSync("src/symbols/outlines.rs",
    "// Copyright 2026, compose-miuix-ui contributors\n// SPDX-License-Identifier: Apache-2.0\n"+
    "// Derived from miuix-icons-symbol by tools/import-symbols.mjs. The same terms apply to outlines.bin.\n"+
    "catalog! {\n"+entries.join("\n")+"\n}\n");
console.log(entries.length+" symbols, "+data.length+" bytes");
