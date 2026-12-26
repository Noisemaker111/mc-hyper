// What the scorer does with files, the same way on Linux and Windows: no shell, and no program but `tar`.
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, linkSync, mkdirSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { dirname, join, resolve, sep } from "node:path";
import { crc32, inflateRawSync } from "node:zlib";

const WINDOWS = process.platform === "win32";
/** What a program's file name ends in. */
export const EXE = WINDOWS ? ".exe" : "";

/** Unpacks a zip or jar into `to`: each file at the path `place` gives its name, or nowhere if it gives none. */
export function unzip(zip: Buffer, to: string, place: (name: string) => string | undefined) {
  let end = zip.length - 22;
  while (end >= 0 && zip.readUInt32LE(end) !== 0x06054b50) end--;
  if (end < 0) throw new Error("not a whole zip: it has no directory");
  const root = resolve(to) + sep;
  for (let n = zip.readUInt16LE(end + 10), at = zip.readUInt32LE(end + 16); n--; ) {
    if (zip.readUInt32LE(at) !== 0x02014b50) throw new Error("the zip's directory is broken");
    const how = zip.readUInt16LE(at + 10), sum = zip.readUInt32LE(at + 16), packed = zip.readUInt32LE(at + 20), long = zip.readUInt16LE(at + 28), head = zip.readUInt32LE(at + 42);
    const name = zip.toString("utf8", at + 46, at + 46 + long);
    at += 46 + long + zip.readUInt16LE(at + 30) + zip.readUInt16LE(at + 32);
    const placed = name.endsWith("/") ? undefined : place(name);
    if (!placed) continue;
    const file = resolve(to, placed);
    if (!file.startsWith(root)) throw new Error(`${name} would land outside its folder`);
    const from = head + 30 + zip.readUInt16LE(head + 26) + zip.readUInt16LE(head + 28), body = zip.subarray(from, from + packed);
    if (how !== 0 && how !== 8) throw new Error(`${name} is packed in a way (${how}) this does not know`);
    const bytes = how ? inflateRawSync(body) : body;
    if (crc32(bytes) !== sum) throw new Error(`${name} did not unpack whole`);
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, bytes);
  }
}

/** Unpacks a .tar.xz into the folder `to`. On Windows whichever `tar` knows xz: the system's, one on PATH, or Git's own. */
export function untar(archive: Buffer, to: string) {
  const git = () => join(spawnSync("git", ["--exec-path"], { encoding: "utf8" }).stdout.trim(), "../../../usr/bin");
  const tars = WINDOWS ? [join(process.env.SystemRoot ?? "C:\\Windows", "System32\\tar.exe"), Bun.which("tar"), join(git(), "tar.exe")].filter((t): t is string => !!t && existsSync(t)) : ["tar"];
  const said: string[] = [];
  for (const tar of new Set(tars)) {
    // By its standard input: Git's tar takes `C:` in a file's name for a machine's.
    const r = spawnSync(tar, ["-xJf", "-"], { cwd: to, input: archive, env: WINDOWS ? { ...process.env, PATH: `${dirname(tar)};${process.env.PATH}` } : process.env });
    if (r.status === 0) return;
    said.push(`${tar}: ${r.error ?? r.stderr}`);
  }
  throw new Error(`no tar here unpacks xz:\n${said.join("\n")}`);
}

/** `to` stands for `from` without a copy of it. Windows gives an ordinary user no symbolic links, but junctions and hard links. */
export function link(from: string, to: string) {
  if (!WINDOWS) return symlinkSync(from, to);
  if (statSync(from).isDirectory()) return symlinkSync(from, to, "junction");
  try { linkSync(from, to); } catch { copyFileSync(from, to); } // another drive
}
