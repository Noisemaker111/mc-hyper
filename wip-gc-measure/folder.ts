// makes the 15-plugin Paper folder the scorer plays on: folder.ts <dir>
const T = "/srv/t3/.t3/worktrees/Projects/t3-71a02c3c-629a455a5cc8ccb4/mc-hyper/truth-pack/server/";
const { folder, stacks } = await import(T + "folders.ts"); const { WIDE } = await import(T + "wide.ts"); const { version } = await import(T + "wire.ts").catch(() => ({ version: null }));
const mod = await import(T + "wide.ts"); const scripts = await import(T + "scripts.ts");
const settings = (mod as any).settings ?? (scripts as any).settings; if (!settings) throw new Error("no settings export");
folder(stacks()[WIDE.paper.stack], process.argv[2], settings(767, "plugins"), "StockBot", `world-${WIDE.paper.stack}`);
