import { mmtRoot, oracle } from "./mmt-oracle.ts";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
if (import.meta.main) oracle("api-demand");
export const { indexDemand } = await import(pathToFileURL(join(mmtRoot, "bench/oracle/api-demand.ts")).href);
