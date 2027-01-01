/**
 * Runs the client's own shaders without a graphics card: WGSL in, JavaScript functions out. It covers the language the
 * client's shaders use and refuses the rest by name, so a shader is never half understood.
 *
 * Vectors and matrices are plain arrays, structures are objects. Textures belong to whoever runs it: `host.sample` gets
 * a texture's name and the place asked for.
 */
type Fn = (...args: any[]) => any;
export interface Host { u: any; sample: (texture: string, uv: number[]) => number[] }
export interface Shader { run: Record<string, Fn>; host: Host; uniforms: (raw: Buffer) => any }
interface Token { t: string; k: "id" | "num" | "op"; at: number }
interface Value { js: string; type: string }

const GENERIC = /^(vec[234]|mat4x4|array|bitcast|ptr|texture_\w+)$/;
const SWIZZLE: Record<string, number> = { x: 0, y: 1, z: 2, w: 3, r: 0, g: 1, b: 2, a: 3 };
const LEVELS = [["||"], ["&&"], ["|"], ["^"], ["&"], ["==", "!="], ["<", ">", "<=", ">="], ["<<", ">>"], ["+", "-"], ["*", "/", "%"]];

const dot = (a: number[], b: number[]) => { let s = 0; for (let i = 0; i < a.length; i++) s += a[i]! * b[i]!; return s; };
const length = (a: number[] | number) => (Array.isArray(a) ? Math.sqrt(dot(a, a)) : Math.abs(a));
const word = new DataView(new ArrayBuffer(4));
/** What a shader may call that looks at each number of a vector by itself: what is done to one, and what comes back (`0`, `1`, `2`: the type of that argument). */
const EACH: Record<string, [string, number]> = {
  abs: ["Math.abs(a)", 0], floor: ["Math.floor(a)", 0], ceil: ["Math.ceil(a)", 0], sqrt: ["Math.sqrt(a)", 0], sin: ["Math.sin(a)", 0], cos: ["Math.cos(a)", 0], exp: ["Math.exp(a)", 0], log2: ["Math.log2(a)", 0],
  sign: ["Math.sign(a)", 0], fract: ["a-Math.floor(a)", 0], pow: ["Math.pow(a,b)", 0], min: ["Math.min(a,b)", 0], max: ["Math.max(a,b)", 0], clamp: ["Math.min(Math.max(a,b),c)", 0],
  mix: ["a*(1-c)+b*c", 0], step: ["(b>=a?1:0)", 1], smoothstep: ["run.smooth(a,b,c)", 2],
  // One point is asked at a time, close up: the picture does not change from it to the next.
  dpdx: ["0", 0], dpdy: ["0", 0],
};
/** And what takes a vector whole. */
const BUILT_IN: Record<string, [Fn, string | number]> = {
  dot: [dot, "f32"], length: [length, "f32"], normalize: [(a: number[]) => { const l = length(a); return a.map((x) => x / l); }, 0],
  cross: [(a: number[], b: number[]) => [a[1]! * b[2]! - a[2]! * b[1]!, a[2]! * b[0]! - a[0]! * b[2]!, a[0]! * b[1]! - a[1]! * b[0]!], 0],
  select: [(no, yes, which) => (which ? yes : no), 0],
};
const SUMS: Record<string, [string, string]> = { "+": ["add", "a+b"], "-": ["sub", "a-b"], "*": ["mul", "a*b"], "/": ["div", "a/b"] };
const run = {
  transform: (m: number[], v: number[]) => [0, 1, 2, 3].map((r) => m[r]! * v[0]! + m[r + 4]! * v[1]! + m[r + 8]! * v[2]! + m[r + 12]! * v[3]!),
  float: (bits: number) => { word.setUint32(0, bits); return word.getFloat32(0); },
  smooth: (lo: number, hi: number, x: number) => { const t = Math.min(Math.max((x - lo) / (hi - lo), 0), 1); return t * t * (3 - 2 * t); },
};

export function compileShader(text: string): Shader {
  const tokens: Token[] = [];
  const pattern = /\s+|\/\/[^\n]*|\/\*[\s\S]*?\*\/|(0x[0-9a-fA-F]+u?|\d+\.\d*(?:e[+-]?\d+)?f?|\.\d+f?|\d+[uif]?)|([A-Za-z_]\w*)|(->|<=|>=|==|!=|&&|\|\||<<|\+\+|--|[-+*/%&|^]=|[-+*/%&|^~!<>=()[\]{},;:.@])/y;
  while (pattern.lastIndex < text.length) {
    const at = pattern.lastIndex, m = pattern.exec(text);
    if (!m) throw new Error(`the shader holds a letter this does not read: ${text.slice(at, at + 30)}`);
    if (m[1]) tokens.push({ t: m[1], k: "num", at }); else if (m[2]) tokens.push({ t: m[2], k: "id", at }); else if (m[3]) tokens.push({ t: m[3], k: "op", at });
  }
  let p = 0;
  const fail = (what: string): never => { throw new Error(`${what} is not something this runs: ...${text.slice(Math.max(0, (tokens[p]?.at ?? 0) - 60), (tokens[p]?.at ?? 0) + 60)}...`); };
  const peek = (t: string) => tokens[p]?.t === t;
  const take = (t?: string) => { const got = tokens[p]; if (!got || (t !== undefined && got.t !== t)) return fail(`"${got?.t}" where "${t}" belongs`); p++; return got.t; };
  const maybe = (t: string) => peek(t) && (p++, true);

  const structs = new Map<string, [string, string][]>(), functions = new Map<string, string>(), globals = new Map<string, Value>();
  let scopes: Map<string, Value>[] = [];
  const type = (): string => {
    const name = take();
    if (!GENERIC.test(name) || !peek("<")) return name;
    take("<"); const of: string[] = [];
    do of.push(tokens[p]!.k === "num" ? take() : type()); while (maybe(","));
    take(">");
    return name === "array" ? `array<${of[0]}>` : `${name}<${of[0]}>`;
  };
  const inner = (t: string) => t.match(/<(.*)>$/)?.[1] ?? fail(`an element of ${t}`);
  const isVec = (t: string) => t.startsWith("vec");
  /** The small functions the shader's lines call, each written out for the lengths it is used with: a loop over so few numbers costs many times what they do. */
  const helpers = new Map<string, string>();
  const helper = (name: string, body: string, given: Value[]) => {
    if (!helpers.has(name)) helpers.set(name, `function ${name}(${given.map((_, i) => "abcd"[i]).join()}){return ${body}}`);
    return `${name}(${given.map((v) => v.js).join()})`;
  };
  const sizeOf = (v: Value) => (isVec(v.type) ? Number(v.type[3]) : 1);
  /** `what` done to each number of the vectors among `given`, or to `given` as they are where none is one. */
  const each = (name: string, what: string, given: Value[]) => {
    const sizes = given.map(sizeOf), n = Math.max(...sizes);
    if (sizes.some((k) => k !== 1 && k !== n)) return fail(`${name} of ${given.map((v) => v.type).join(" and ")}`);
    const one = (i: number) => what.replace(/\b[abc]\b/g, (k) => (sizes["abc".indexOf(k)] === 1 ? k : `${k}[${i}]`));
    return helper(`${name}$${sizes.join("")}`, n === 1 ? one(0) : `[${Array.from({ length: n }, (_, i) => one(i)).join()}]`, given);
  };
  const loose = (t: string) => t === "int" || t === "float";
  const settle = (t: string) => (t === "int" ? "i32" : t === "float" ? "f32" : t);
  const whole = (t: string) => t === "i32" || t === "u32" || t === "int";
  const attributes = () => { while (maybe("@")) { take(); if (maybe("(")) while (take() !== ")"); } };
  const find = (name: string) => { for (let i = scopes.length - 1; i >= 0; i--) if (scopes[i]!.has(name)) return scopes[i]!.get(name)!; return globals.get(name) ?? fail(`the name ${name}`); };

  const args = () => { take("("); const got: Value[] = []; while (!peek(")")) { got.push(expression()); if (!maybe(",")) break; } take(")"); return got; };
  const primary = (): Value => {
    const { t, k } = tokens[p]!;
    if (k === "num") { p++; const n = String(Number(t.replace(/(?<!0x[0-9a-f]*)[uif]$/i, "").replace(/u$/, ""))); return { js: n, type: t.endsWith("u") ? "u32" : t.startsWith("0x") ? "int" : t.endsWith("i") ? "i32" : /[.f]/.test(t) ? "float" : "int" }; }
    if (maybe("(")) { const v = expression(); take(")"); return { js: `(${v.js})`, type: v.type }; }
    if (k !== "id") return fail(`"${t}"`);
    if (t === "true" || t === "false") { p++; return { js: t, type: "bool" }; }
    if (GENERIC.test(t) && tokens[p + 1]!.t === "<") {
      const made = type(), a = args(), list = a.map((v) => v.js).join(",");
      if (made.startsWith("bitcast")) { const to = inner(made); return /f32/.test(to) && /u32/.test(a[0]!.type) ? { js: each("float", "run.float(a)", a), type: to } : fail(`bitcast from ${a[0]!.type} to ${to}`); }
      const n = Number(made[3]), sizes = a.map(sizeOf);
      if (!isVec(made) || a.length === n) return { js: `[${list}]`, type: made };
      if (!a.length) return { js: `[${new Array(n).fill(0)}]`, type: made };
      const all = sizes.flatMap((k, i) => (k === 1 ? ["abcd"[i]!] : Array.from({ length: k }, (_, j) => `${"abcd"[i]}[${j}]`)));
      if (all.length !== n && all.length !== 1) return fail(`${made} of ${a.map((v) => v.type).join(" and ")}`);
      return { js: helper(`vec${n}$${sizes.join("")}`, `[${all.length === 1 ? new Array(n).fill("a") : all}]`, a), type: made };
    }
    p++;
    if (!peek("(")) return find(t);
    const a = args(), list = a.map((v) => v.js).join(",");
    if (t === "f32") return { js: `(+${list})`, type: "f32" };
    if (t === "u32") return { js: whole(a[0]!.type) ? `(${list}>>>0)` : `(Math.trunc(Math.max(${list},0))>>>0)`, type: "u32" };
    if (t === "i32") return { js: `(Math.trunc(${list})|0)`, type: "i32" };
    if (functions.has(t)) return { js: `${t}$(${list})`, type: functions.get(t)! };
    if (t === "textureSample" || t === "textureSampleLevel") return { js: `host.sample("${a[0]!.js}",${a[2]!.js})`, type: "vec4<f32>" };
    if (t === "textureSampleCompare") return { js: "1", type: "f32" }; // nothing stands between a lone point and the sun
    const known = EACH[t] ?? BUILT_IN[t] ?? fail(`the function ${t}`);
    // `max(1, x)` has x's type.
    return { js: EACH[t] ? each(t, EACH[t]![0], a) : `${t}$(${list})`, type: typeof known[1] === "string" ? known[1] : loose(a[known[1]]!.type) ? (a.find((v) => !loose(v.type) && v.type !== "bool")?.type ?? a[known[1]]!.type) : a[known[1]]!.type };
  };
  const postfix = (): Value => {
    let v = primary();
    for (;;) {
      if (maybe(".")) {
        const name = take();
        if (structs.has(v.type)) v = { js: `${v.js}.${name}`, type: structs.get(v.type)!.find(([n]) => n === name)?.[1] ?? fail(`${v.type}.${name}`) };
        else if (isVec(v.type) && [...name].every((c) => c in SWIZZLE)) {
          const at = [...name].map((c) => SWIZZLE[c]);
          v = at.length === 1 ? { js: `${v.js}[${at[0]}]`, type: inner(v.type) } : { js: helper(`swizzle$${at.join("")}`, `[${at.map((i) => `a[${i}]`)}]`, [v]), type: `vec${at.length}<${inner(v.type)}>` };
        } else return fail(`${v.type}.${name}`);
      } else if (maybe("[")) { const i = expression(); take("]"); v = { js: `${v.js}[${i.js}]`, type: inner(v.type) }; }
      else return v;
    }
  };
  const unary = (): Value => {
    if (maybe("-")) { const v = unary(); return { js: isVec(v.type) ? each("neg", "-a", [v]) : `(-${v.js})`, type: v.type }; }
    if (maybe("!")) { const v = unary(); return { js: `(!${v.js})`, type: "bool" }; }
    return postfix();
  };
  const combine = (op: string, a: Value, b: Value): Value => {
    if (["&&", "||"].includes(op)) return { js: `(${a.js}${op}${b.js})`, type: "bool" };
    if (["==", "!=", "<", ">", "<=", ">="].includes(op)) return isVec(a.type) ? fail(`comparing ${a.type}`) : { js: `(${a.js}${op === "==" || op === "!=" ? op + "=" : op}${b.js})`, type: "bool" };
    if (a.type.startsWith("mat")) return op === "*" && b.type === "vec4<f32>" ? { js: `run.transform(${a.js},${b.js})`, type: b.type } : fail(`${a.type} ${op} ${b.type}`);
    if (isVec(a.type) || isVec(b.type)) {
      const t = isVec(a.type) ? a.type : b.type, sum = SUMS[op];
      return sum && inner(t) === "f32" ? { js: each(sum[0], sum[1], [a, b]), type: t } : fail(`${a.type} ${op} ${b.type}`);
    }
    const t = ["<<", ">>"].includes(op) ? a.type : loose(a.type) ? (a.type === "float" && b.type === "int" ? "float" : b.type) : a.type;
    if (!["<<", ">>"].includes(op) && !loose(a.type) && !loose(b.type) && a.type !== b.type) return fail(`${a.type} ${op} ${b.type}`);
    if (!whole(t)) return "+-*/%".includes(op) ? { js: `(${a.js}${op}${b.js})`, type: t } : fail(`${a.type} ${op} ${b.type}`);
    const end = t === "u32" ? ">>>0" : "|0";
    if (op === "/") return { js: `(Math.trunc(${a.js}/${b.js})${end})`, type: t };
    if (op === "*") return { js: `(Math.imul(${a.js},${b.js})${end})`, type: t };
    return { js: `((${a.js}${op === ">>" && t === "u32" ? ">>>" : op}${b.js})${end})`, type: t };
  };
  const binary = (level: number): Value => {
    if (level === LEVELS.length) return unary();
    let v = binary(level + 1);
    for (;;) {
      // `>>` is read as two, since `vec4<vec2<f32>>` ends in them too.
      const two = peek(">") && tokens[p + 1]?.t === ">" && tokens[p + 1]!.at === tokens[p]!.at + 1;
      const op = two ? ">>" : (tokens[p]?.t ?? "");
      if (!LEVELS[level]!.includes(op)) return v;
      p += two ? 2 : 1;
      v = combine(op, v, binary(level + 1));
    }
  };
  const expression = () => binary(0);

  const declare = (name: string, t: string) => { scopes[scopes.length - 1]!.set(name, { js: `${name}_`, type: settle(t) }); return `${name}_`; };
  const empty = (t: string): string => (structs.has(t) ? `{${structs.get(t)!.map(([n, of]) => `${n}:${empty(of)}`).join()}}` : isVec(t) ? `new Array(${t[3]}).fill(0)` : t === "bool" ? "false" : t.startsWith("mat") || t.startsWith("array") ? fail(`an empty ${t}`) : "0");
  const simple = (): string => {
    if (peek("let") || peek("const") || peek("var")) {
      const changes = take() === "var", name = take(), told = maybe(":") ? type() : undefined;
      if (!maybe("=")) return `let ${declare(name, told!)}=${empty(told!)}`;
      const v = expression(), t = told ?? v.type;
      return `let ${declare(name, t)}=${changes && isVec(t) ? `${v.js}.slice()` : changes && structs.has(t) ? `{...${v.js}}` : v.js}`;
    }
    const to = postfix();
    if (maybe("++")) return `${to.js}=${combine("+", to, { js: "1", type: "int" }).js}`;
    if (maybe("=")) return `${to.js}=${expression().js}`;
    const op = tokens[p]!.t;
    if (/^[-+*/%&|^]=$/.test(op)) { p++; return `${to.js}=${combine(op[0]!, to, expression()).js}`; }
    return to.js;
  };
  const block = (): string => { take("{"); scopes.push(new Map()); let js = "{"; while (!peek("}")) js += statement(); take("}"); scopes.pop(); return `${js}}`; };
  const statement = (): string => {
    if (peek("{")) return block();
    if (maybe("if")) { const c = expression(); let js = `if(${c.js})${block()}`; if (maybe("else")) js += `else ${peek("if") ? statement() : block()}`; return js; }
    if (maybe("while")) { const c = expression(); return `while(${c.js})${block()}`; }
    if (maybe("for")) {
      take("("); scopes.push(new Map());
      const a = peek(";") ? "" : simple(); take(";"); const c = peek(";") ? "" : expression().js; take(";"); const n = peek(")") ? "" : simple(); take(")");
      const js = `for(${a};${c};${n})${block()}`; scopes.pop(); return js;
    }
    let js: string;
    if (maybe("return")) js = peek(";") ? "return" : `return ${expression().js}`;
    else if (maybe("discard")) js = "return null";
    else if (peek("break") || peek("continue")) js = take();
    else js = simple();
    take(";");
    return `${js};`;
  };

  // First every name and its type, since a function may be used above where it stands; then what each does.
  const later: [string, [string, string][], number][] = [];
  let constants = "";
  while (p < tokens.length) {
    attributes();
    if (maybe("struct")) {
      const name = take(), fields: [string, string][] = []; take("{");
      while (!peek("}")) { attributes(); const f = take(); take(":"); fields.push([f, type()]); maybe(","); }
      take("}"); maybe(";"); structs.set(name, fields);
    } else if (maybe("var")) {
      if (maybe("<")) while (take() !== ">");
      const name = take(); take(":"); const t = type(); take(";");
      globals.set(name, { js: structs.has(t) ? `host.${name}` : name, type: t });
    } else if (maybe("const")) {
      const name = take(), told = maybe(":") ? type() : undefined; take("="); const v = expression(); take(";");
      constants += `const ${name}_=${v.js};`; globals.set(name, { js: `${name}_`, type: settle(told ?? v.type) });
    } else if (maybe("fn")) {
      const name = take(), given: [string, string][] = []; take("(");
      while (!peek(")")) { attributes(); const n = take(); take(":"); given.push([n, type()]); maybe(","); }
      take(")"); let back = "void"; if (maybe("->")) { attributes(); back = type(); }
      functions.set(name, back); later.push([name, given, p]);
      let deep = 0; do { const t = take(); if (t === "{") deep++; if (t === "}") deep--; } while (deep > 0);
    } else if (!maybe(";")) fail(`"${tokens[p]!.t}"`);
  }
  let js = `"use strict";${constants}`;
  for (const [name, [f]] of Object.entries(BUILT_IN)) if (f) js += `const ${name}$=known.${name}[0];`;
  for (const [name, given, at] of later) { p = at; scopes = [new Map()]; const names = given.map(([n, t]) => declare(n, t)); js += `function ${name}$(${names.join()})${block()}`; }
  js += [...helpers.values()].join("");
  const host: Host = { u: {}, sample: () => fail("a texture nobody gave") };
  const made = new Function("run", "known", "host", `${js}return{${later.map(([n]) => `${n}:${n}$`).join()}}`)(run, BUILT_IN, host);
  const layout = structs.get(globals.get("u")?.type ?? "") ?? fail("a shader without its uniforms");
  const uniforms = (raw: Buffer) => {
    const u: any = {}; let at = 0;
    for (const [name, t] of layout) { const n = t.startsWith("mat4x4") ? 16 : t === "vec4<f32>" ? 4 : fail(`the uniform ${name}: ${t}`); u[name] = Array.from({ length: n }, (_, i) => raw.readFloatLE(at + i * 4)); at += n * 4; }
    if (at > raw.length) throw new Error(`the shaders read ${at} bytes about the frame and the client gives ${raw.length}`);
    return u;
  };
  return { run: made, host, uniforms };
}
