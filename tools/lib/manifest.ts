// The pinned inputs of tools/manifest.toml, typed. Asking for something that is not pinned throws NotPinned with the
// exact command that pins it, so a tool fails in preflight (seconds) instead of after an hour of downloads.
import { join } from "node:path";
import raw from "../manifest.toml";

export const MANIFEST_PATH = join(import.meta.dir, "..", "manifest.toml");

interface VanillaPin { server_sha1: string; mappings_sha1?: string; java: number }
interface UrlPin { url: string; sha1?: string; sha256?: string; size?: number }
interface JdkPin { release: string; url: string; sha256: string; windows_url?: string; windows_sha256?: string }
interface Manifest {
  bun: string;
  vanilla: Record<string, VanillaPin>;
  jdk: Record<string, JdkPin>;
  packs: Record<string, UrlPin>;
  loaders: Record<string, UrlPin>;
  files: Record<string, UrlPin>;
  cargo: Record<string, string>;
  calcite: { repo: string; commit: string };
}

export const manifest = raw as unknown as Manifest;

export class NotPinned extends Error {
  constructor(what: string, fix: string) { super(`${what} is not pinned in tools/manifest.toml; ${fix}`); }
}

export const BUN_VERSION = manifest.bun;

export function vanillaPin(mc: string): VanillaPin {
  const p = manifest.vanilla?.[mc];
  if (!p) throw new NotPinned(`Minecraft ${mc}`, `pin it with: bun tools/pin.ts vanilla ${mc}`);
  return p;
}

/** The JDK major a Minecraft version runs on: Mojang's javaVersion.majorVersion for it (pinned beside its jar). Loaders
 * and packs on that version use the same JDK, so no tool hardcodes 8/17/21 per loader. */
export const javaForMc = (mc: string) => vanillaPin(mc).java;
/** Mojang's content-addressed download for a pinned sha1 (server jar or mappings); preflight checks this same host. */
export const vanillaUrl = (sha1: string, file: "server.jar" | "server.txt") => `https://piston-data.mojang.com/v1/objects/${sha1}/${file}`;

export function jdkPin(major: number): JdkPin {
  const p = manifest.jdk?.[String(major)];
  if (!p) throw new NotPinned(`JDK ${major}`, `pin it with: bun tools/pin.ts jdk ${major}`);
  if (process.platform !== "win32") return p;
  if (!p.windows_url || !p.windows_sha256) throw new NotPinned(`JDK ${major} for Windows`, "add windows_url and windows_sha256 of the same release beside it");
  return { release: p.release, url: p.windows_url, sha256: p.windows_sha256 };
}

export function packPin(name: string): UrlPin {
  const p = manifest.packs?.[name];
  if (!p) throw new NotPinned(`pack ${name}`, `pin its server-files zip with: bun tools/pin.ts pack ${name} <url>`);
  return p;
}

export function loaderPin(id: string): UrlPin {
  const p = manifest.loaders?.[id];
  if (!p) throw new NotPinned(`loader installer ${id}`, `pin it with: bun tools/pin.ts loader ${id} <installer url>`);
  return p;
}

export function filePin(name: string): UrlPin {
  const p = manifest.files?.[name];
  if (!p) throw new NotPinned(`file ${name}`, `pin it with: bun tools/pin.ts file ${name} <url>`);
  return p;
}

export function cargoProfile(workspace: "mchyper" | "calcite"): string {
  const p = manifest.cargo?.[workspace];
  if (!p) throw new NotPinned(`the cargo profile of ${workspace}`, `add ${workspace} = "<profile>" under [cargo]`);
  return p;
}
