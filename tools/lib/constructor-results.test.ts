import { expect, test } from "bun:test";
import { attempts, compare, declarationLookup, enumMember, missingClasses, selectGroup, formatProgress, platformErrors, progress, startupSummary, summarize, verifyArchives } from "./constructor-results";

const selected = ["1\tOne", "1\tOther", "2\tTwo", "3\tThree", "3\tExtra", "4\tClient"];
const first = "method not found: api/Shared.read(I)V";
const overload = "method not found: api/Shared.read(J)V";
test("allow a new attempt only for a previously unsupported entrypoint", () => {
  const skipped = attempts("1\tOne\ta\t\tunsupported_constructor\t\t", ["1\tOne"]);
  const returned = attempts("1\tOne\ta\t(Lapi/Container;)V\treturned\t\treg=a", ["1\tOne"]);
  expect(compare(skipped, returned)).toMatchObject({firstAttempts:1, newlyReturned:1, returnToFailure:0});
  expect(() => compare(returned, skipped)).toThrow("different constructors");
  expect(() => compare(skipped, [{...returned[0],id:"other"}])).toThrow("different constructors");
});
const evidence = [
  "1\tOne\ta\t()V\tfailed\t" + first + "\tminecraft:item=a:item",
  "1\tOther\ta\t()V\tfailed\t" + first + "\t",
  "2\tTwo\tb\t()V\tfailed\t" + first + "\t",
  "3\tThree\tc\t()V\tfailed\t" + overload + "\t",
  "3\tExtra\tc\t()V\treturned\t\tminecraft:block=c:block",
  "4\tClient\t\t\tfiltered\t\t",
].join("\n") + "\n";

test("progress separates attempts from selected entries, jars and returns", () => {
  const rows = attempts(evidence, selected);
  const errors = platformErrors("3\tExtra\tLib\tmissing\n".repeat(2) +
    "1\tOne\tLib\tmissing\n1\tOther\tLib\tother\n", rows, "Lib: missing");
  expect(errors.matching).toEqual([rows[0], rows[4]]);
  const result = progress(summarize(rows, 5), errors);
  expect(result).toEqual({
    attemptedConstructors:{value:5,total:6}, returned:{value:1,total:5},
    returnedWithoutInitError:{value:0,total:5}, returnedWithInitError:{value:1,total:1},
    failedConstructors:{value:4,total:5}, attemptedJars:{value:3,total:5},
    jarsWithoutAttempt:{value:2,total:5}, jarsWithFailure:{value:3,total:3},
    jarsWithAllAttemptsReturned:{value:0,total:3}, jarsWithInitError:{value:2,total:3},
    jarsWithAllAttemptsClean:{value:0,total:3},
  });
  expect(platformErrors("", rows).allReturnsClean).toBe(0); // mixed jar
  expect(platformErrors("", rows.slice(4)).allReturnsClean).toBe(1);
  const filtered = rows.slice(-1);
  const empty = formatProgress(progress(summarize(filtered, 5), platformErrors("", filtered)));
  expect(empty).toContain("0/0 (no observations)");
  expect(empty).not.toMatch(/NaN|Infinity/);
});

test("count each affected jar once and expose gaps, overloads and partial registrations", () => {
  const rows = attempts(evidence, selected);
  const result = summarize(rows, 5);
  expect(result).toMatchObject({attemptedJars:3, failedJars:3, top12Jars:3,
    signatures:2, noAttempt:2, returnedAndFailed:1});
  expect(result.ranked[0]).toMatchObject({error:first, jars:[1,2], partialWrites:1});
  expect(result.families).toEqual([{name:"method lookup on api/Shared", jars:[1,2,3], errors:[first,overload]}]);
  rows[3].jar = 1;
  expect(summarize(rows, 5).top12Jars).toBe(2);
});

test("suppressed platform failures remain visible on return without double counting jars", () => {
  const rows = attempts(evidence, selected);
  const errors = "1\tOne\tLib\tmissing\n1\tOther\tLib\tmissing\n3\tExtra\tLib\tmissing\n3\tExtra\tFile\tother\n";
  const report = platformErrors(errors, rows);
  expect(report).toMatchObject({callers:3, returned:1, jars:2});
  expect(report.ranked[0]).toEqual({error:"Lib: missing", jars:[1,3]});
  expect(platformErrors("", rows).jars).toBe(0);
  expect(() => platformErrors(errors.replace("Extra", "Unknown"), rows)).toThrow();
});

test("a later failure is distinct from returning and losing a write is visible", () => {
  const before = attempts(evidence, selected);
  const after = attempts(evidence.replace(first, "next failure")
    .replace("minecraft:item=a:item", "").replace("failed\t" + overload, "returned\t")
    .replace("returned\t\tminecraft:block", "failed\tunexpected\tminecraft:block"), selected);
  const diff = compare(before, after);
  expect(diff).toMatchObject({newlyReturned:1, returnToFailure:1, changedFailure:1});
  expect(diff.changed[0].writesChanged).toBeTrue();
  expect(diff.callersWithRemovedWrites).toBe(1);
  expect(diff.changed[0].removedWrites).toEqual(["minecraft:item=a:item"]);
  expect(() => attempts(evidence.slice(0, evidence.lastIndexOf("4\t")), selected)).toThrow();
  expect(() => attempts(evidence.replace("2\tTwo", "2\tOne"), selected)).toThrow();
  expect(() => attempts(evidence.replace(first, ""), selected)).toThrow();
  after[0].descriptor = "(I)V";
  expect(() => compare(before, after)).toThrow();
});

test("returning callers keep ordered evidence without inflating repeated failures or shared jars", () => {
  const rows = attempts(evidence, selected);
  for (const row of rows.slice(0,3)) { row.status = "returned"; row.error = ""; }
  const history = "1\tOne\tInit\tmissing\n1\tOne\tLog\tlookup\n1\tOne\tLog\tlookup\n" +
    "1\tOther\tInit\tmissing\n2\tTwo\tInit\tmissing\n2\tTwo\tLog\tlookup\n" +
    "3\tThree\tInit\tmissing\n3\tExtra\tFile\tother\n";
  const errors = platformErrors(history,rows);
  expect(errors.returned).toBe(4);
  expect(errors.returnedFailures).toHaveLength(2);
  expect(errors.returnedFailures[0]).toEqual({
    error:"Init: missing", jars:[1,2], firstAcrossAllJars:3,
    callers:[{jar:1,owner:"One"},{jar:1,owner:"Other"},{jar:2,owner:"Two"}],
    later:[{error:"Log: lookup",callers:2}],
  });
  const summary = startupSummary(progress(summarize(rows,4),errors),errors,"Jon's run");
  expect(summary.clean).toBeFalse();
  expect(summary.text).toContain("3/4 affected returns in 2 jars");
  expect(summary.text).toContain("Later in 2/3");
  expect(summary.text).toContain("--compare 'Jon''s run' --plan --match 'Init: missing'");
  const check=(cohort:typeof rows, events:string)=>{
    const init=platformErrors(events,cohort);
    return startupSummary(progress(summarize(cohort,4),init),init).clean;
  };
  expect(check(rows.slice(0,1),"")).toBeTrue();
  expect(check(rows.slice(0,1),"1\tOne\tInit\tmissing")).toBeFalse();
  expect(check(rows,"")).toBeFalse();
  expect(check(rows.slice(-1),"")).toBeFalse();
});

test("first observed initializer per caller is distinct from overlapping owner counts", () => {
  const rows = attempts(evidence, selected);
  const result = platformErrors("1\tOne\tjava/io/WinNTFileSystem\tmissing\n" +
    "1\tOne\tjava/util/Locale\tmissing\n1\tOther\tjava/io/WinNTFileSystem\tmissing\n" +
    "2\tTwo\tjava/util/Locale\tmissing\n2\tTwo\torg/example/Library\tfailed\n", rows);
  expect(result.byOwner).toEqual({windows:1, otherJdk:2, libraries:1});
  expect(result.returnedWithoutInitError).toBe(1);
  expect(result.first).toEqual([{error:"java/io/WinNTFileSystem: missing", jars:[1]},
    {error:"java/util/Locale: missing", jars:[2]}]);
});

test("initializer rankings merge changing handles while keeping slots and original selections", () => {
  const selected = Array.from({length:10},(_,i)=>(i+1)+"\tEntry");
  const rows = attempts(selected.map(k=>k+"\tmod\t()V\treturned\t\t").join("\n"), selected);
  const log = selected.map((k,i)=>k+"\tLib\tFieldOutOfBounds("+i+", "+(i===9?12:11)+")").join("\n");
  const init = platformErrors(log,rows);
  expect(init.first.map(g=>g.jars.length)).toEqual([9,1]);
  expect(selectGroup(rows,log,[init.first[0].error]).attempts).toBe(9);
  expect(selectGroup(rows,log,["FieldOutOfBounds(1, 11)"]).attempts).toBe(1);
});

test("moving heap handles cannot count as progress but different field slots remain visible", () => {
  const row = (handle:number, slot:number) => attempts(evidence.replace(first,
    "invalid bytecode: getfield api/Entry.flag FieldOutOfBounds(" + handle + ", " + slot + ")"), selected);
  expect(compare(row(452, 7), row(736, 7)).changed).toHaveLength(0);
  expect(compare(row(452, 7), row(736, 8)).changedFailure).toBe(1);
});

test("warm scan rechecks every input and rejects an archive with a changed digest", async () => {
  const file = import.meta.path;
  const hash = new Bun.CryptoHasher("sha256").update(await Bun.file(file).bytes()).digest("hex");
  const rows = Array.from({length:7}, (_, i) => [i+1, hash, file].join("\t"));
  const counts: number[] = [];
  await verifyArchives(rows, n => counts.push(n));
  expect(counts).toEqual([1,2,3,4,5,6,7]);
  rows[5] = rows[5].replace(hash, "0".repeat(64));
  await expect(verifyArchives(rows, () => {})).rejects.toThrow("Changed archive");
});

test("group replay takes an ordered union across terminal and initializer errors", () => {
  const rows = attempts(evidence, selected);
  const errors = "1\tOne\tLib\tmissing\n".repeat(2) + "3\tExtra\tLib\tmissing\n2\tTwo\tDep\tmissing\n";
  const group = selectGroup(rows, errors, ["Lib: missing", "Shared.read(I)", "missing"]);
  expect(group.selected).toEqual([rows[0],rows[1],rows[2],rows[4]]);
  expect(group).toMatchObject({jars:3, terminalJars:2, failedJars:2, attempts:4, withWrites:2});
  expect(group.groups[0]).toMatchObject({terminalJars:0, initializerJars:2, returned:1});
  expect(() => selectGroup(rows, errors, ["missing", "typo"])).toThrow("typo");
  expect(() => selectGroup(rows, errors, [""])).toThrow("Empty");
  expect(() => selectGroup(rows, "4\tClient\tLib\tmissing", ["missing"])).toThrow("unattempted");
});

test("missing class expansion needs exact names and keeps member misses and absent providers out", () => {
  const rows = attempts(evidence.replaceAll(first, "class not found: api/Outer$Builder")
    .replace(overload, "class not found: missing/Other"),selected);
  expect(missingClasses(rows, name => name.startsWith("api/") ? {name} : undefined)).toEqual(["api/Outer$Builder"]);
  expect(missingClasses(rows, () => ({name:"wrong/Name"}))).toEqual([]);
  expect(missingClasses(attempts(evidence, selected), name => ({name}))).toEqual([]);
});

test("enum group verifies the actual field, method, flags and declaring class", () => {
  const type = "Lapi/Choice;";
  const constant = "field not found: api/Choice.A:" + type;
  const values = "method not found: api/Choice.values()[" + type;
  const decl = {name:"api/Choice", access:0x4001, superName:"java/lang/Enum",
    fields:[{name:"A", access:0x4019, desc:type, attrs:[]}],
    methods:[{name:"values", access:9, desc:"()[" + type, attrs:[]}]};
  const lookup = () => decl;
  const rows = attempts(evidence.replace(first, values), selected);
  expect(selectGroup(rows, "3\tExtra\tLib\t" + constant, [], lookup).selected).toEqual([rows[0],rows[4]]);
  expect(enumMember(values.replace("()[", "()"), lookup)).toBeFalse();
  expect(enumMember(constant.replace(".A:", ".B:"), lookup)).toBeFalse();
  expect(enumMember(constant, () => undefined)).toBeFalse();
  decl.fields[0].access = 0x19;
  expect(enumMember(constant, lookup)).toBeFalse();
  decl.access = 1;
  expect(enumMember(values, lookup)).toBeFalse();
  expect(() => declarationLookup(new Uint8Array([1]), "wrong")).toThrow("Changed declaration");
});

test("identical return totals cannot conceal one recovered and one newly dirty caller", () => {
  const rows = attempts(evidence.replace(first, "").replace("failed\t\t", "returned\t\t"), selected);
  const event = "1\tOne\tLib\tmissing\n";
  const other = "3\tExtra\tLib\tmissing\n";
  const diff = compare(rows, rows, {before:event, after:other});
  expect(diff).toMatchObject({newlyReturned:0, cleanGains:1, cleanLosses:1, initializerChanges:2});
  expect(diff.changed[0]).toMatchObject({oldInit:["Lib: missing"],newInit:[]});
  const repeated = compare(rows, rows, {before:event, after:event.repeat(2)});
  expect(repeated).toMatchObject({cleanGains:0, cleanLosses:0, initializerChanges:1});
  expect(repeated.changed[0].newInit).toHaveLength(2);
  expect(compare(rows,rows).cleanGains).toBeUndefined();
});
