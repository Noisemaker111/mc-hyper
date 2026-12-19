// Persistent Node file notifications. Bun on Linux can lose a second
// same-file write before the previous event has left its coalescing window.
import {watch, readdirSync} from "node:fs";
import {join} from "node:path";

const roots = ["crates","tools","lib"];
const watchers = new Map();
function attach(dir, initial) {
  if (watchers.has(dir)) return;
  const child = name => join(dir,name).replaceAll("\\","/");
  watchers.set(dir,watch(dir,(kind,name)=>{
    if (!name) throw Error("Missing watch filename in " + dir);
    const file=child(name);
    if (dir==="." && !roots.includes(file) && !["Cargo.toml","Cargo.lock","package.json"].includes(file)) return;
    if (kind==="rename") {
      for (const [path,watcher] of watchers) {
        if (path===file || path.startsWith(file+"/")) {
          watcher.close();
          watchers.delete(path);
        }
      }
      let entries;
      try { entries=readdirSync(dir,{withFileTypes:true}); }
      catch (error) { if (error.code==="ENOENT") return; throw error; }
      if (entries.some(e=>e.name===name && e.isDirectory())) attach(file,false);
    }
    console.log(JSON.stringify(file));
  }));
  if (dir===".") return;
  for (const entry of readdirSync(dir,{withFileTypes:true})) {
    const file=child(entry.name);
    if (entry.isDirectory()) attach(file,initial);
    else if (!initial && entry.isFile()) console.log(JSON.stringify(file));
  }
}
// Parent keeps stdin open. An unexpected parent exit closes the watcher too.
process.stdin.on("end",()=>process.exit(0)).resume();
for (const dir of [...roots,"."]) attach(dir,true);
console.log("ready");
