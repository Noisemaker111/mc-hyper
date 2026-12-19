import { expect, test } from "bun:test";
import { attempts, compare, platformErrors, summarize } from "./constructor-results";

const selected = ["1\tOne", "1\tOther", "2\tTwo", "3\tThree", "3\tExtra", "4\tClient"];
const first = "method not found: api/Shared.read(I)V";
const overload = "method not found: api/Shared.read(J)V";
const evidence = [
  "1\tOne\ta\t()V\tfailed\t" + first + "\tminecraft:item=a:item",
  "1\tOther\ta\t()V\tfailed\t" + first + "\t",
  "2\tTwo\tb\t()V\tfailed\t" + first + "\t",
  "3\tThree\tc\t()V\tfailed\t" + overload + "\t",
  "3\tExtra\tc\t()V\treturned\t\tminecraft:block=c:block",
  "4\tClient\t\t\tfiltered\t\t",
].join("\n") + "\n";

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
  expect(() => attempts(evidence.slice(0, evidence.lastIndexOf("4\t")), selected)).toThrow();
  expect(() => attempts(evidence.replace("2\tTwo", "2\tOne"), selected)).toThrow();
  expect(() => attempts(evidence.replace(first, ""), selected)).toThrow();
  after[0].descriptor = "(I)V";
  expect(() => compare(before, after)).toThrow();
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
