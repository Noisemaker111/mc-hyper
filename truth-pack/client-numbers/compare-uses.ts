/** What the client says, begins and changes by itself when a block or an item is used, against vanilla's own client. */
import { Reader } from "./reader";
import type { Report } from "./report";

const ACTS = ["", "use on", "use", "swing", "interact", "holds on using", "rests", "opens"];
const told = (did: number[]) => did.map((d) => `${ACTS[d >> 1]}${d & 1 ? " (other hand)" : ""}`).join(", ") || "nothing";

/** The packets of a use among the frames written, as the recording names them; one it knows nothing of is told by its number. */
function acts(wire: Buffer): number[] {
  const found: number[] = [];
  const number = (from: Buffer, at: { i: number }) => { let n = 0, shift = 0, b = 0; do { b = from[at.i++]!; n |= (b & 127) << shift; shift += 7; } while (b & 128 && at.i < from.length); return n; };
  for (const at = { i: 0 }; at.i < wire.length;) {
    const length = number(wire, at), body = wire.subarray(at.i, at.i + length);
    at.i += length;
    const id = body[0]!;
    // use_item_on, use_item, swing, interact; set_carried_item is asked elsewhere.
    if (id === 0x38) found.push(2 + body[1]!);
    else if (id === 0x39) found.push(4 + body[1]!);
    else if (id === 0x36) found.push(6 + body[1]!);
    else if (id === 0x16) found.push(8);
    else if (id !== 0x2f) found.push(1000 + id);
  }
  return found;
}

export function compareUses(said: Buffer, answered: Buffer, report: Report) {
  const s = new Reader(said), o = new Reader(answered, true);
  const names = new Map<number, string>();
  const at = (r: Reader) => `${r.i8()},${r.i8()},${r.i8()}`;
  for (let cases = s.i32(); cases > 0; cases--) {
    const things = s.utf().split("+"), where = s.utf(), story = s.utf();
    const theirs = new Map<string, number>(), ours = new Map<string, number>();
    for (let n = s.u8(); n > 0; n--) { const cell = at(s), state = s.u16(); names.set(state, s.utf()); theirs.set(cell, state); }
    for (let n = o.u8(); n > 0; n--) { const cell = at(o); ours.set(cell, o.u32()); }
    const held = new Map<number, string>(), holds = new Map<number, string>();
    for (let n = s.u8(); n > 0; n--) { const slot = s.u8(); held.set(slot, `${s.u16()}x${s.u8()}`); }
    for (let n = o.u8(); n > 0; n--) { const slot = o.u8(); holds.set(slot, `${o.u32()}x${o.u8()}`); }
    const tells = s.u8() === 1, did = Array.from({ length: s.u8() }, () => s.u8());
    const does = acts(Buffer.from(Array.from({ length: o.u32() }, () => o.u8())));
    for (let n = o.u8(); n > 0; n--) does.push(o.u8());
    const cell = [...new Set([...theirs.keys(), ...ours.keys()])].find((c) => theirs.get(c) !== ours.get(c));
    const slot = [...new Set([...held.keys(), ...holds.keys()])].find((i) => held.get(i) !== holds.get(i));
    for (const thing of things) {
      const check = `${thing}, ${where}`;
      report.asked(check, tells);
      const method = thing.split(" ")[2];
      if (cell !== undefined) {
        const a = theirs.get(cell), b = ours.get(cell);
        const cause = a === undefined ? "the client changes a cell vanilla leaves" : b === undefined ? "a block is not changed" : "it lies another way";
        report.wrong(check, `${cause} (${method})`, thing, `${story}: at ${cell} true ${a === undefined ? "unchanged" : names.get(a)}; ours ${b === undefined ? "unchanged" : (names.get(b) ?? `state ${b}`)}`);
      } else if (slot !== undefined) {
        report.wrong(check, slot === 255 ? `a use lasts another time (${method})` : `the inventory changes another way (${method})`, thing, `${story}: slot ${slot} true ${held.get(slot) ?? "unchanged"} (item x count); ours ${holds.get(slot) ?? "unchanged"}`);
      } else if (did.join() !== does.join()) {
        report.wrong(check, `it is said or begun another way (${method})`, thing, `${story}: true ${told(did)}; ours ${told(does)}`);
      }
    }
  }
  if (o.at !== answered.length) throw new Error(`the client answered ${answered.length - o.at} bytes more than was asked`);
}

export const families = { "uses": compareUses };
