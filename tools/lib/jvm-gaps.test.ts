import { expect, test } from "bun:test";
import { walkCode } from "./jvm-gaps-class";
import { hostBodies, matcher } from "./jvm-gaps-host";

const source = `
priv fn try_host_native(owner: str, name: str, desc: str) -> Option<Option<JvmVal>> {
    if owner == "java/lang/Math" || owner == "java/lang/StrictMath" {
        if name == "abs" && desc == "(I)I" { return .Some(.Some(x)) }
    }
    if owner != "java/util/List" { return .None }
    if name == "size" { return .Some(.Some(y)) }
    .None
}
priv fn try_unsafe(name: str) -> Option<Option<JvmVal>> {
    if name == "getInt" { return .Some(.None) }
    .None
}
priv fn try_outer(owner: str, name: str) -> Option<Option<JvmVal>> {
    if owner == "jdk/internal/misc/Unsafe" {
        if try_unsafe(name)? is .Some(res) { return .Some(res) }
    }
    .None
}
fn run() { try_host_native(a, b, c) try_outer(a, b) }
`;

test("host bodies are read with their guards", () => {
  const has = matcher(hostBodies([{ file: "t.blood", text: source }]).methods);
  expect(!!has("java/lang/StrictMath", "abs", "(I)I")).toBe(true);
  expect(!!has("java/lang/Math", "abs", "(J)J")).toBe(false);
  expect(!!has("java/util/List", "size", "()I")).toBe(true);
  expect(!!has("java/util/Set", "size", "()I")).toBe(false);
  expect(!!has("jdk/internal/misc/Unsafe", "getInt", "(J)I")).toBe(true);
  expect(!!has("java/lang/Other", "getInt", "(J)I")).toBe(false);
});

test("bytecode walk keeps its place across a tableswitch and wide", () => {
  // nop, tableswitch 0..0 (padded), wide iload, invokestatic #7
  const code = Buffer.from([0, 0xaa, 0, 0, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 9, 0xc4, 0x15, 0, 1, 0xb8, 0, 7]);
  const seen: [number, number][] = [];
  walkCode(code, (op, index) => seen.push([op, index]));
  expect(seen).toEqual([[0xb8, 7]]);
});
