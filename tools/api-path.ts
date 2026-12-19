import { mmtRoot, oracle } from "./mmt-oracle.ts";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
if (import.meta.main) oracle("api-path");
export const { pathBetween, queryBatch, queryPath } = await import(pathToFileURL(join(mmtRoot, "bench/oracle/api-path.ts")).href);
export type { Request } from "../../modding-accelerator/bench/oracle/api-path.ts";
