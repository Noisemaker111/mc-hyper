// compute: coordinator — use the same local archive cache as api-demand.
import assert from "node:assert/strict";
import {closeSync, openSync, readSync} from "node:fs";
import {join} from "node:path";
import {StringDecoder} from "node:string_decoder";
import {indexDemand} from "./api-demand";
import {compareDemand, splitInputs} from "./lib/pack-reuse";

// Large packs generate hundreds of MB of references. Keep only platform targets.
function* lines(dir:string) {
  const fd = openSync(join(dir, "demand.tsv"), "r");
  const buf = Buffer.alloc(1 << 20), decoder = new StringDecoder();
  let tail = "";
  try {
    for (;;) {
      const size = readSync(fd, buf);
      if (!size) break;
      const chunk = (tail + decoder.write(buf.subarray(0,size))).split(/\r?\n/);
      tail = chunk.pop()!;
      yield* chunk;
    }
    tail += decoder.end();
    if (tail) yield tail;
  } finally { closeSync(fd); }
}

const [base, next, namespace, extra] = Bun.argv.slice(2);
assert(base && next && namespace && !extra,
  "pack-reuse.ts BASE_MODS NEXT_MODS SHARED_NAMING_NAMESPACE (same game mappings required)");
const manifest = (dir:string) => Bun.file(join(dir,"inputs.tsv")).text();
const a = await indexDemand([base]), b = await indexDemand([next]);
const {novel,...counts} = splitInputs(await manifest(a.out), await manifest(b.out));
console.log({namespace, ...counts, differentBytes:novel.length});
if (novel.length) {
  // Aggregate rows cannot be subtracted. A shared jar and a new jar can call
  // the same member. Re-aggregate from the per-archive MMT cache instead.
  const c = counts.identical ? await indexDemand(novel.map(([,path])=>path)) : b;
  assert.deepEqual(splitInputs(await manifest(a.out),await manifest(c.out)).novel,novel,
    "Changed archive during comparison");
  const {groups,unseen} = compareDemand(lines(a.out),lines(c.out));
  console.log("Static references in different archives. Seen means exact owner, name and descriptor.");
  console.table(groups);
  const output = join(c.out, "reuse-vs-" + new Bun.CryptoHasher("sha256").update(await manifest(a.out)).digest("hex") + ".json");
  await Bun.write(output, JSON.stringify({namespace, ...counts, base:a.out, next:b.out,
    differentBytes:novel.length, groups, unseen},null,2));
  console.log("Previously unseen targets by distinct archive count",output);
}
