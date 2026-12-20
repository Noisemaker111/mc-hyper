import { expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { prepareInputs, restoreInputs } from "./constructor-pool";

test("constructor transfer preserves Java home, module identity, manifest order and binary controls without local paths", async () => {
  const dir = mkdtempSync(join(tmpdir(),"probe-bundle-"));
  try {
    const jar = "a".repeat(64), jmod = "b".repeat(64);
    const local = join(dir,"private path");
    const rows = jar+"\t"+local+".jar\n"+jmod+"\t"+join(local,"jmods","java.base.jmod");
    await Bun.write(join(local,"release"),'JAVA_VERSION="21.0.13"\r\nOTHER="private path"\r\n');
    await Bun.write(join(dir,"libraries.tsv"),rows);
    await Bun.write(join(dir,"inputs.tsv"),"1\t"+jar+"\t"+local+".jar\n");
    await Bun.write(join(dir,"patched-game.tsv"),jar+"\t"+local+".jar\tfoo/Bar");
    await Bun.write(join(dir,"enum.class"),new Uint8Array([0,255]));
    await Bun.write(join(dir,"enum-values.txt"),"VALUE COMMON 0 common");
    await Bun.write(join(dir,"unrelated.txt"),"do not send");
    const { manifest, key } = await prepareInputs(dir);
    const files = await Bun.file(manifest).json();
    expect(files.map((f:{sha256:string}) => f.sha256)).toEqual([jar,jmod,key]);
    const data = await Bun.file(files.at(-1).path).json();
    expect(data["libraries.tsv"]).toBe(jar+"\t"+jar+".jar\n"+jmod+"\tjmods/java.base.jmod");
    expect(data.javaVersion).toBe("21.0.13");
    expect(JSON.stringify(data)).not.toContain("private path");
    expect(data["inputs.tsv"]).toBe("1\t"+jar+"\t"+jar+".jar\n");
    expect(data["patched-game.tsv"]).toBe(jar+"\t"+jar+".jar\tfoo/Bar");
    expect(data["enum.class"]).toBe("AP8=");
    expect(Buffer.from(data["enum-values.txt"],"base64").toString()).toBe("VALUE COMMON 0 common");
    expect(data["unrelated.txt"]).toBeUndefined();
    expect(await Bun.file(join(dir,"libraries.tsv")).text()).toBe(rows);
    const restored = join(dir,"worker");
    await Bun.write(join(dir,key),JSON.stringify(data));
    await Bun.write(join(dir,jar),"archive");
    await Bun.write(join(dir,jmod),"boot");
    await restoreInputs(dir,key,restored);
    expect(await Bun.file(join(restored,"jmods","java.base.jmod")).text()).toBe("boot");
    expect(await Bun.file(join(restored,"release")).text()).toBe('JAVA_VERSION="21.0.13"\n');
    expect(await Bun.file(join(restored,"patched-game.tsv")).text()).toBe(jar+"\t"+join(restored,jar+".jar")+"\tfoo/Bar");
    expect(await Bun.file(join(restored,"enum.class")).bytes()).toEqual(new Uint8Array([0,255]));
  } finally {
    rmSync(dir,{recursive:true,force:true});
  }
});
