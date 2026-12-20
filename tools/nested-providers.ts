#!/usr/bin/env bun
// Read-only: resolve one owner (and optionally one field/method) against the
// exact jars pinned by a saved run's inputs.tsv, following JarJar metadata.
//   bun tools/nested-providers.ts RUN --owner INTERNAL/NAME
//     [--field NAME:DESC | --method NAME:DESC] [--inputs-sha256 HEX] [--json]
// Writes nothing. Exit 2 = precondition failed (digest/args), 3 = the owner
// or member was not found in a root or selected nested jar.
import { readFileSync } from "node:fs";
import { basename, join } from "node:path";
import { parseArgs } from "node:util";
import { buildProviderIndex, type MemberRef } from "./lib/nested-providers";

const { values, positionals } = parseArgs({
  args: process.argv.slice(2),
  allowPositionals: true,
  options: {
    owner: { type: "string" },
    field: { type: "string" },
    method: { type: "string" },
    "inputs-sha256": { type: "string" },
    json: { type: "boolean" },
  },
});

function fail(code: number, message: string): never {
  console.error(`nested-providers: ${message}`);
  process.exit(code);
}

if (positionals.length !== 1 || !values.owner) fail(2, "usage: bun tools/nested-providers.ts RUN --owner INTERNAL/NAME [--field NAME:DESC | --method NAME:DESC] [--inputs-sha256 HEX] [--json]");
if (values.field && values.method) fail(2, "--field and --method are mutually exclusive");

const parseMember = (kind: "field" | "method", raw: string | undefined): MemberRef | undefined => {
  if (raw === undefined) return undefined;
  const i = raw.indexOf(":");
  return i < 0 ? { kind, name: raw } : { kind, name: raw.slice(0, i), desc: raw.slice(i + 1) };
};
const member = parseMember("field", values.field) ?? parseMember("method", values.method);

const runDir = positionals[0];
const inputsText = readFileSync(join(runDir, "inputs.tsv"), "utf8");
const inputsSha = new Bun.CryptoHasher("sha256").update(inputsText).digest("hex");
if (values["inputs-sha256"] && values["inputs-sha256"] !== inputsSha)
  fail(2, `inputs.tsv sha256 is ${inputsSha}, expected ${values["inputs-sha256"]}`);

const rows = inputsText.split(/\r?\n/).filter(Boolean).map((line) => {
  const [id, hash, ...rest] = line.split("\t");
  if (!/^\d+$/.test(id) || !/^[0-9a-f]{64}$/.test(hash) || !rest.length) fail(2, `bad inputs.tsv row: ${line.slice(0, 120)}`);
  return { jar: Number(id), sha256: hash, file: rest.join("\t") };
});
for (const [i, r] of rows.entries()) if (r.jar !== i + 1) fail(2, "inputs.tsv ids must be sequential");

for (const r of rows) {
  const h = new Bun.CryptoHasher("sha256");
  for await (const chunk of Bun.file(r.file).stream()) h.update(chunk);
  if (h.digest("hex") !== r.sha256) fail(2, `changed archive for jar ${r.jar}: ${r.file}`);
}

const index = buildProviderIndex(rows.map((r) => ({
  label: `${r.jar}:${basename(r.file)}`,
  read: () => readFileSync(r.file),
})));

const owner = values.owner;
const locations = index.findClass(owner);
const result = member ? index.lookupMember(owner, member) : undefined;
const located = locations.some((l) => l.kind !== "nested-not-selected");
const found = member ? result?.status === "found" : located;

if (values.json) {
  console.log(JSON.stringify({ runDir, inputsSha256: inputsSha, stats: index.stats, problems: index.problems, locations, result }, null, 2));
} else {
  const s = index.stats;
  console.log(`nested-providers ${runDir} inputs.tsv sha256 ${inputsSha}`);
  console.log(`sources=${s.sources} detectedOccurrences=${s.detectedOccurrences} distinctNestedJars=${s.distinctNestedJars} selected=${s.selected} ambiguous=${s.ambiguous} unverifiedRange=${s.unverifiedRange} absent=${s.absent} blockedObfuscated=${s.blockedObfuscated} problems=${index.problems.length}`);
  for (const p of index.problems.slice(0, 20)) console.log(`  problem ${p.kind} ${p.label}: ${p.detail}`);
  if (!locations.length) console.log(`owner ${owner}: absent from every root and detected nested jar`);
  for (const l of locations)
    console.log(`owner ${owner}: ${l.kind} depth=${l.depth} ${l.label}${l.group ? ` (${l.group}:${l.artifact} ${l.selectionStatus})` : ""}`);
  if (result) {
    if (result.status === "found")
      console.log(`member ${result.member.kind} ${result.member.name}:${result.member.desc}: found via ${result.via.join(" -> ")} declared by ${result.declaringOwner} in ${result.location.label}`);
    else if (result.status === "member-not-found")
      console.log(`member ${result.member.kind} ${result.member.name}:${result.member.desc ?? ""}: member-not-found (searched ${result.searched.join(", ")})`);
    else
      console.log(`member ${result.member.kind} ${result.member.name}:${result.member.desc ?? ""}: ${result.status}`);
  }
}
process.exit(found ? 0 : 3);
