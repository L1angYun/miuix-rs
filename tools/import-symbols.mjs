// SPDX-License-Identifier: GPL-3.0-only
// One-time conversion of the upstream base91/varint outlines. No runtime JS.
import {
    copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync,
    renameSync, rmSync, unlinkSync, writeFileSync,
} from "node:fs";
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
// Parse the generated getter only. Reject unsupported arguments instead of
// silently using the Rust defaults for different metrics or native colors.
function metadata(file, text) {
    const [getter, extra] = text.matchAll(
        /^val MiuixIcons\.Symbol\.([A-Z]\w*): VariableSymbol\s+get\(\) = \w+ \?: VariableSymbol\(\r?\n([\s\S]*?)^ *\)\.also\b/gm
    );
    if (!getter || extra || file !== getter[1]+".kt") throw Error("Invalid symbol getter in "+file);
    const args = new Map();
    for (const line of getter[2].trim().split(/\r?\n/)) {
        const arg = line.trim().match(/^(\w+) = (.+),$/);
        if (!arg || args.has(arg[1])) throw Error("Invalid or duplicate field in "+file);
        args.set(arg[1], arg[2]);
    }
    function take(field, pattern, fallback) {
        if (!args.has(field) && fallback !== undefined) return fallback;
        const match = args.get(field)?.match(pattern);
        if (!match) throw Error("Invalid "+field+" in "+file);
        args.delete(field);
        return match[1];
    }
    const name = take("name", /^"(\w+)"$/);
    if (name !== getter[1]) throw Error("Inconsistent symbol name in "+file);
    const category = take("category", /^SymbolCategory\.(Core|Content|Layout)$/);
    const encoded = take("encodedData", /^"([^"]+)"$/);
    const color = take("defaultColor", /^Color\(0x([\da-fA-F]{8})\)$/, "0");
    // Zero is the Rust catalog's sentinel for Color.Unspecified.
    if (color === "00000000") throw Error("Unsupported transparent black in "+file);
    const metric = (key, fallback=0) => Number(take(key, /^(-?\d+)$/, fallback));
    const metrics = [metric("advanceWidth", 1330), metric("advanceWidthDeltaMin"), metric("advanceWidthDeltaMax")];
    if (args.size) throw Error("Unsupported fields in "+file+": "+[...args.keys()].join(", "));
    return {name, category, encoded, color, metrics};
}

const data=[], entries=[], names=new Set();
function i16(n) {
    if (n<-32768||n>32767) throw Error("Coordinate out of range");
    data.push(n&255,(n>>8)&255);
}
for(const file of readdirSync(dir).filter(f=>f.endsWith(".kt")).sort()) {
    const text=readFileSync(join(dir,file),"utf8");
    const {name, category, encoded, color, metrics}=metadata(file,text);
    const key=name.toLowerCase();
    if (names.has(key)) throw Error("Duplicate symbol in "+file);
    names.add(key);
    const bytes=decode(encoded);
    entries.push('    ('+name+', '+data.length+', "'+category+'", 0x'+color+'),');
    let p=0;
    function uint() {
        let n=0, s=0;
        for (;;) {
            if(p>=bytes.length||s>=32) throw Error("Invalid varint");
            const x=bytes[p++];
            if(s===28 && x>15) throw Error("Varint overflow in "+file);
            n|=(x&127)<<s;
            if(x<128)return n>>>0;
            s+=7;
        }
    }
    const int=()=>{const n=uint();return (n>>>1)^-(n&1)};
    const count=uint(), len=uint(), ends=[];
    if(!count || count>len || len>32767) throw Error("Invalid outline size in "+file);
    for(let i=0;i<count;i++) {
        const size=uint();
        if(!size) throw Error("Empty contour in "+file);
        ends.push((ends[i-1]??0)+size);
    }
    if(ends.at(-1)!==len)throw Error(file);
    const flags=bytes.slice(p,p+Math.ceil(len/8)); p+=flags.length;
    let x=0,y=0;
    const pts=Array.from({length:len},()=>[x+=int(),y+=int()]);
    for(let master=0;master<2;master++)for(const pt of pts)pt.push(int(),int());
    if(p!==bytes.length)throw Error("Trailing data in "+file);
    metrics.forEach(i16);
    i16(count);ends.forEach(i16);
    pts.forEach((pt,i)=>{data.push((flags[i>>3]>>(i&7))&1);pt.forEach(i16)});
}
if (!entries.length) throw Error("No symbol sources in "+dir);
const table =
    "// Copyright 2026, compose-miuix-ui contributors\n// SPDX-License-Identifier: Apache-2.0\n"+
    "// Derived from miuix-icons-symbol by tools/import-symbols.mjs. The same terms apply to outlines.bin.\n"+
    "catalog! {\n"+entries.join("\n")+"\n}\n";

// Stage both files before replacing either. The private directory excludes
// concurrent imports and retains recovery files if rollback itself fails.
const output = join("src", "symbols");
const stage = join(output, ".import-symbols");
const binary = join(output, "outlines.bin");
const previous = join(stage, "previous.bin");
mkdirSync(stage);
let keepStage = false;
try {
    const newBin = join(stage, "outlines.bin");
    const newTable = join(stage, "outlines.rs");
    writeFileSync(newBin, Buffer.from(data));
    writeFileSync(newTable, table);
    const hadBinary = existsSync(binary);
    if (hadBinary) copyFileSync(binary, previous);
    renameSync(newBin, binary);
    try {
        renameSync(newTable, join(output, "outlines.rs"));
    } catch (error) {
        try {
            if (hadBinary) renameSync(previous, binary);
            else unlinkSync(binary);
        } catch (rollback) {
            keepStage = true;
            throw new AggregateError([error, rollback], "Recover symbol files from "+stage);
        }
        throw error;
    }
} finally {
    if (!keepStage) rmSync(stage, {recursive: true});
}
console.log(entries.length+" symbols, "+data.length+" bytes");
