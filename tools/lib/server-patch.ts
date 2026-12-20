import {join} from "node:path";
import {pathToFileURL} from "node:url";
import {mmtRoot} from "../mmt-oracle";
import {zipEntries} from "./jar";

export async function serverPatch(root:string,libraries:string,declarations:string) {
  const oracle = await import(pathToFileURL(join(mmtRoot,"bench/oracle/server-patch.ts")).href);
  return oracle.verifyServerPatch(root,libraries,declarations,zipEntries);
}

export async function verifiedGameFields(libraries:string,declaration:string):
    Promise<{owner:string,name:string,desc:string}[]> {
  const oracle = await import(pathToFileURL(join(mmtRoot,"bench/oracle/server-patch.ts")).href);
  return oracle.verifiedGameFields(libraries,declaration);
}
