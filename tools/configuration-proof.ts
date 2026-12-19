import { mmtRoot, oracle } from "./mmt-oracle.ts";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
if (import.meta.main) oracle("configuration-proof");
export const { discovery, configuration, capture } = await import(pathToFileURL(join(mmtRoot, "bench/oracle/configuration-proof.ts")).href);
