// Compare the platform used by the last pack probe, independently of the
// newer JDK on PATH used by the class-file scanner.
import assert from "node:assert/strict";
import { homedir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";

const root = resolve(import.meta.dir, "..");
assert(Bun.argv.length === 3, "bun tools/platform-proof.ts CONSTRUCTOR_RUN");
const run = resolve(Bun.argv[2]);
const rows = (await Bun.file(join(run, "libraries.tsv")).text()).trimEnd()
  .split(/\r?\n/).map(line => line.split("\t"));
async function pinned(pattern: RegExp) {
  const matches = rows.filter(([, file]) => file && pattern.test(basename(file)));
  assert.equal(matches.length, 1, "Expected one pinned input matching " + pattern);
  const [hash, file] = matches[0];
  assert.equal(new Bun.CryptoHasher("sha256").update(await Bun.file(file).bytes()).digest("hex"),
    hash, "Changed platform input " + file);
  return resolve(file);
}
const base = await pinned(/^java\.base\.jmod$/);
const guava = await pinned(/^guava-[\d.]+-jre\.jar$/);
const dist = await pinned(/^mergetool-.*-api\.jar$/);
const loader = await pinned(/^loader-[\d.]+\.jar$/);
const home = dirname(dirname(base));
assert.equal(base, join(home, "jmods", "java.base.jmod"));
if (process.env.MCHYPER_JDK) assert.equal(resolve(process.env.MCHYPER_JDK), home, "Selected JDK differs from pack");
const mapped = process.env.MCHYPER_MAPPED_SERVER_JAR ?? join(homedir(), ".mmt/game/1.21.1/minecraft-1.21.1-named.jar");
assert(await Bun.file(mapped).exists(), "Missing 1.21.1 mapped server jar");
// Metadata comparison takes two explicit archive indices. Verify the entire
// classpath used by javac and NeoForge as well as the selected providers.
const pair = process.env.MCHYPER_METADATA_INPUTS;
if (pair) {
  const ids = pair.split(",");
  assert(ids.length === 2 && new Set(ids).size === 2);
  const inputs = (await Bun.file(join(run, "inputs.tsv")).text()).trimEnd().split(/\r?\n/).map(row => row.split("\t"));
  for (const [hash, file] of [...rows, ...ids.map(id => {
    const selected = inputs.find(row => row[0] === id);
    assert(selected, "Unknown metadata input " + id);
    return selected.slice(1);
  })]) {
    assert.equal(new Bun.CryptoHasher("sha256").update(await Bun.file(file).bytes()).digest("hex"), hash, file);
  }
}
const env = {...process.env, MCHYPER_METADATA_RUN: run, MCHYPER_JDK: home, MCHYPER_GUAVA: guava, MCHYPER_FML_JAR: loader, MCHYPER_DIST_JAR: dist, MCHYPER_MAPPED_SERVER_JAR: mapped};
console.log("Using", home, "with", basename(dist));
for (const [target, filters] of [
  [["--lib"], ["mod_shims::"]],
  [["--test", "platform_bytecode_lift_proof"], ["installed_dist_matches_constructor_and_environment",
    "real_file_normalization_matches_selected_jdk", "real_service_loader_matches_selected_jdk", "class_loading_matches_selected_jdk", "resource_lookup_matches_selected_jdk",
    "saved_properties_match_selected_jdk", "selected_resources_share_class_scan_and_preserve_archive_boundaries"]],
]) {
  const result = Bun.spawnSync(["cargo", "test", "--locked", "-p", "mchyper-jvmrt", ...target, "--", "--include-ignored", ...(pair ? [] : ["--skip", "installed_metadata_matches_loader"]), ...filters],
    {cwd: root, env, stderr: "inherit"});
  const log = result.stdout.toString();
  console.log(log);
  assert(result.success, "Rust platform comparison failed");
  const required = target[0] === "--lib" ? ["unsafe_initialization_matches_selected_jdk",
    ...(pair ? ["installed_metadata_matches_loader"] : []),
    "guava_loggers_match_selected_jdk", "public_fields_match_selected_jdk",
    "mapped_properties_expose_mutations_to_compiled_field_reads"] : filters;
  for (const test of required) assert(log.includes(test + " ... ok"), "Missing comparison " + test);
}
