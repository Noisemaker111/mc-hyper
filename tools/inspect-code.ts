// Command: `bun run inspect-code FILE:10-20 'FILE::literal' ...` — Read bounded source windows and pinned Java bytecode in one call.
import assert from "node:assert/strict";
import {basename, dirname, join} from "node:path";
import {parseArgs} from "node:util";
import {main, need, verify} from "../lib/run";

export function windows(lines:string[], query:string, context:number) {
  const range=/^:(\d+)(?:-(\d+))?$/.exec(query);
  const numbers=new Set<number>();
  if (range) {
    const from=Number(range[1]), to=Number(range[2]??range[1]);
    assert(from>=1 && to>=from && to<=lines.length, "Range outside 1-"+lines.length);
    for(let n=from;n<=Math.min(to,from+80);n++) numbers.add(n);
  } else {
    const term=query.slice(2);
    assert(query.startsWith("::") && term, "Use :START-END or ::literal");
    for(let i=0;i<lines.length && numbers.size<81;i++) {
      if (!lines[i].includes(term)) continue;
      for(let n=Math.max(1,i+1-context);n<=Math.min(lines.length,i+1+context);n++) numbers.add(n);
    }
    assert(numbers.size,"No matches for "+term);
  }
  const output=[...numbers].slice(0,80).map(n=>{
    const s=lines[n-1];
    return n+" "+(s.length<=240 ? s : s.slice(0,216)+" … ["+s.length+" chars]");
  });
  if (numbers.size>80) output.push("… output limited to 80 lines");
  return output;
}

function reader(run?:string) {
  const files=new Map<string,string[]>();
  const verified=new Set<string>();
  const read=(path:string)=>Bun.file(path).text();
  async function bytecode(source:string) {
    assert(run,"Pass --run CONSTRUCTOR_RUN for @archive/class.name");
    const match=/^@([\w.-]+)\/([\w$.]+)$/.exec(source);
    assert(match,"Expected @game/class.name, @jdk/class.name or @library-prefix/class.name");
    const [,prefix,owner]=match;
    const manifest=await read(join(run,"libraries.tsv"));
    const report=await Bun.file(join(run,"report.json")).json();
    assert.equal(Bun.SHA256.hash(manifest,"hex"),report.libraryDigest,"Changed libraries");
    const rows=manifest.trimEnd().split(/\r?\n/).map(line=>line.split("\t"));
    async function pin(candidates:string[][]) {
      assert.equal(candidates.length,1,"Expected one archive for "+source);
      const [expected,path]=candidates[0];
      if(!verified.has(expected+"\t"+path)) {
        assert.equal(Bun.SHA256.hash(await Bun.file(path).bytes(),"hex"),expected,"Changed "+path);
        verified.add(expected+"\t"+path);
      }
      return path;
    }
    const base=await pin(rows.filter(([,p])=>basename(p)==="java.base.jmod"));
    const args=["javap","-p","-c","-s","--system",dirname(dirname(base))];
    if(prefix==="game") {
      const entry=(await read(join(run,"declarations.tsv"))).trimEnd().split("\t");
      assert.equal(entry[0],report.declarationDigest,"Changed game pin");
      args.push("-classpath",await pin([entry]));
    } else if(prefix!=="jdk") {
      args.push("-classpath",await pin(rows.filter(([,p])=>basename(p).startsWith(prefix))));
    }
    const child=Bun.spawnSync([...args,owner],{windowsHide:true});
    assert(child.success,child.stderr.toString().slice(0,500));
    return child.stdout.toString();
  }
  return async (source:string)=>{
    if (!files.has(source)) {
      const text=source.startsWith("@") ? await bytecode(source) : await read(source);
      files.set(source,text.replace(/\r?\n$/,"").split(/\r?\n/));
    }
    return files.get(source)!;
  };
}

if (import.meta.main) await main("inspect-code",async args=>{
  const {values,positionals}=parseArgs({args,allowPositionals:true,options:{run:{type:"string"},context:{type:"string",default:"3"}}});
  const context=Number(values.context);
  await need("1–12 requests and 0–20 context lines",()=>positionals.length>=1 && positionals.length<=12 &&
    Number.isInteger(context) && context>=0 && context<=20);
  const load=reader(values.run);
  let errors=0;
  for (const item of positionals) {
    try {
      const match=/^(.+?)(::.+|:\d+(?:-\d+)?)$/.exec(item);
      assert(match,"Use FILE:START-END or FILE::literal");
      console.log(item+"\n"+windows(await load(match[1]),match[2],context).join("\n"));
    } catch (error) {
      console.error(item,String(error).slice(0,400));
      errors++;
    }
  }
  await verify("every requested window found",()=>!errors || errors+" failed requests");
},{scopeByArgs:true});
