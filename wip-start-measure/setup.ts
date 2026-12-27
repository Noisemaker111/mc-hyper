const R=process.argv[2], dir=process.argv[3];
const {folder,stacks}=await import(R+"/truth-pack/server/folders.ts");
const {settings,WIDE}=await import(R+"/truth-pack/server/wide.ts");
const {version}=await import(R+"/truth-pack/server/wire.ts");
const {load}=await import(R+"/truth-pack/server/pack.ts");
const w=WIDE.paper,v=version(w.client);
folder(stacks()[w.stack],dir,settings(v.protocol,w.family),"StockBot",`world-${w.stack}`);
load("wide-paper").sessions.forEach((s:any,i:number)=>require("fs").writeFileSync(`${dir}/${i}.trace`,s.input+"\n"));
