#!/usr/bin/env python3
"""Structural census of payload-registration call routes across mod jars.

Pure-stdlib class-file parser: reads constant pools + Code bytecode and
records only *invoked* methods (invokevirtual/special/static/interface),
never mere constant-pool references. The reference-only control (classes
whose CP mentions PayloadRegistrar but whose bytecode never invokes it)
is reported separately so the two populations cannot be conflated.

Routes recognised (all from bytecode evidence, descriptors verbatim):
  direct_registrar          invoke* owner == PayloadRegistrar
  registrar_acquisition     invoke* returning PayloadRegistrar from the
                            RegisterPayloadHandlersEvent (or any other owner)
  network_registry_register invoke* NetworkRegistry.register(...) -- the
                            lower-level entry point underneath PayloadRegistrar
'organised' wrappers: methods whose body invokes a registration entry point
  (registrar_param_helper / event_handler_entry / other_invoking_method),
  plus provider-intake calls (target descriptor takes a *PayloadProvider).
Provider implementations (classes implementing an interface named
*PayloadProvider) get bounded body hints: PacketFlow getstatic in getFlow,
String ldc in getVersion, ConnectionProtocol getstatic values, iconst in
isOptional -- evidence from bytecode, not executed.

Bounded: one jar at a time, streaming entries, --max-class-bytes and
--limit-jars/--max-classes-per-jar caps, multi-release variants skipped
and counted as unknowns. Two passes (definitions, then call sites of
definitions) so wrappers defined in library jars resolve cross-jar.
Local files only; no game launch; originals never written.
"""
import argparse
import json
import struct
import sys
import zipfile
from collections import Counter, defaultdict
from pathlib import Path

REGISTRAR = "net/neoforged/neoforge/network/registration/PayloadRegistrar"
NETWORK_REGISTRY = "net/neoforged/neoforge/network/registration/NetworkRegistry"
REGISTER_EVENT = "net/neoforged/neoforge/network/event/RegisterPayloadHandlersEvent"
MAX_EXAMPLES = 25

# JVM operand byte-lengths (excluding the opcode byte) for fixed-size ops.
_OPERAND_LEN = {}
for _op, _n in [
    (0x10, 1), (0x11, 2), (0x12, 1), (0x13, 2), (0x14, 2),
    (0x15, 1), (0x16, 1), (0x17, 1), (0x18, 1), (0x19, 1),
    (0x36, 1), (0x37, 1), (0x38, 1), (0x39, 1), (0x3A, 1),
    (0x84, 2), (0xA9, 1), (0xB2, 2), (0xB3, 2), (0xB4, 2), (0xB5, 2),
    (0xB6, 2), (0xB7, 2), (0xB8, 2), (0xB9, 4), (0xBA, 4), (0xBB, 2),
    (0xBC, 1), (0xBD, 2), (0xC0, 2), (0xC1, 2), (0xC5, 3),
    (0xC6, 2), (0xC7, 2), (0xC8, 4), (0xC9, 4),
]:
    _OPERAND_LEN[_op] = _n
for _op in range(0x99, 0xA9):  # if*/goto/jsr, 2-byte branches
    _OPERAND_LEN.setdefault(_op, 2)
INVOKE_OPS = {0xB6: "invokevirtual", 0xB7: "invokespecial",
              0xB8: "invokestatic", 0xB9: "invokeinterface"}


class ParseError(Exception):
    pass


def _u2(d, o):
    return struct.unpack_from(">H", d, o)[0]


def _u4(d, o):
    return struct.unpack_from(">I", d, o)[0]


class ClassFile:
    """Minimal class parser: CP, interfaces, method Code bytes."""
    __slots__ = ("internal_name", "super_name", "interfaces", "methods", "cp")

    def __init__(self, data):
        if len(data) < 10 or data[:4] != b"\xca\xfe\xba\xbe":
            raise ParseError("bad magic")
        cp_count = _u2(data, 8)
        cp = [None] * cp_count
        o = 10
        i = 1
        while i < cp_count:
            if o >= len(data):
                raise ParseError("truncated cp")
            tag = data[o]
            o += 1
            try:
                if tag == 1:
                    ln = _u2(data, o); o += 2
                    cp[i] = ("utf8", data[o:o + ln].decode("utf-8", "replace")); o += ln
                elif tag in (3, 4):
                    cp[i] = ("num", None); o += 4
                elif tag in (5, 6):
                    cp[i] = ("num2", None); o += 8; i += 1
                elif tag == 7:
                    cp[i] = ("class", _u2(data, o)); o += 2
                elif tag == 8:
                    cp[i] = ("string", _u2(data, o)); o += 2
                elif tag in (9, 10, 11):
                    cp[i] = ("fieldref" if tag == 9 else "methodref",
                             _u2(data, o), _u2(data, o + 2)); o += 4
                elif tag == 12:
                    cp[i] = ("nat", _u2(data, o), _u2(data, o + 2)); o += 4
                elif tag == 15:
                    cp[i] = ("mh", data[o], _u2(data, o + 1)); o += 3
                elif tag in (16, 19, 20):
                    cp[i] = ("idx", _u2(data, o)); o += 2
                elif tag in (17, 18):
                    cp[i] = ("dyn", _u2(data, o), _u2(data, o + 2)); o += 4
                else:
                    raise ParseError(f"unknown cp tag {tag}")
            except (struct.error, IndexError) as e:
                raise ParseError(f"cp decode: {e}")
            i += 1
        self.cp = cp
        o += 6  # access, this, super
        self.internal_name = self.class_name(_u2(data, o - 4))
        self.super_name = self.class_name(_u2(data, o - 2))
        if o + 2 > len(data):
            raise ParseError("truncated interfaces")
        nif = _u2(data, o); o += 2
        self.interfaces = []
        for _ in range(nif):
            nm = self.class_name(_u2(data, o)); o += 2
            if nm:
                self.interfaces.append(nm)
        o = self._skip_members(data, o)
        self.methods = self._read_methods(data, o)

    def utf8(self, idx):
        if 0 < idx < len(self.cp) and self.cp[idx] and self.cp[idx][0] == "utf8":
            return self.cp[idx][1]
        return None

    def class_name(self, idx):
        if 0 < idx < len(self.cp) and self.cp[idx] and self.cp[idx][0] == "class":
            return self.utf8(self.cp[idx][1])
        return None

    def nat(self, idx):
        if 0 < idx < len(self.cp) and self.cp[idx] and self.cp[idx][0] == "nat":
            e = self.cp[idx]
            return self.utf8(e[1]), self.utf8(e[2])
        return None, None

    def ref(self, idx):
        """(kind, owner, name, desc) for field/method refs, else None."""
        if not (0 < idx < len(self.cp)) or not self.cp[idx]:
            return None
        e = self.cp[idx]
        if e[0] in ("fieldref", "methodref"):
            nm, ds = self.nat(e[2])
            return (e[0], self.class_name(e[1]), nm, ds)
        return None

    def _skip_members(self, data, o):
        if o + 2 > len(data):
            raise ParseError("truncated members")
        n = _u2(data, o); o += 2
        for _ in range(n):
            o += 6
            na = _u2(data, o); o += 2
            for _ in range(na):
                o += 2
                ln = _u4(data, o); o += 4 + ln
        return o

    def _read_methods(self, data, o):
        methods = []
        if o + 2 > len(data):
            raise ParseError("truncated methods")
        n = _u2(data, o); o += 2
        for _ in range(n):
            access, name_i, desc_i = _u2(data, o), _u2(data, o + 2), _u2(data, o + 4)
            o += 6
            na = _u2(data, o); o += 2
            code = None
            for _ in range(na):
                aname = self.utf8(_u2(data, o)); o += 2
                ln = _u4(data, o); o += 4
                if aname == "Code" and ln >= 8:
                    clen = _u4(data, o + 4)
                    code = data[o + 8:o + 8 + clen]
                o += ln
            methods.append({"name": self.utf8(name_i), "desc": self.utf8(desc_i),
                            "code": code})
        return methods


def iter_instructions(code):
    """Yield (offset, opcode, operand_index_or_None). Skips switch bodies."""
    o, n = 0, len(code)
    while o < n:
        op = code[o]
        if op in (0xAA, 0xAB):  # tableswitch / lookupswitch
            pad = (4 - ((o + 1) % 4)) % 4
            p = o + 1 + pad
            if p + 8 > n:
                return
            if op == 0xAA:
                lo, hi = struct.unpack_from(">ii", code, p + 4)
                o = p + 12 + max(0, hi - lo + 1) * 4
            else:
                npairs = _u4(code, p + 4)
                o = p + 8 + npairs * 8
            continue
        if op == 0xC4:  # wide
            if o + 2 > n:
                return
            o += 6 if code[o + 1] == 0x84 else 4
            continue
        ln = _OPERAND_LEN.get(op, 0)
        if op == 0x12:  # ldc: 1-byte CP index
            idx = code[o + 1] if o + 1 < n else None
        else:
            idx = _u2(code, o + 1) if ln >= 2 and o + 2 < n else None
        yield o, op, idx
        o += 1 + ln


def direction_of(name, owner):
    if owner == NETWORK_REGISTRY and name == "register":
        return "RUNTIME_OPTIONAL_PACKETFLOW_ARG"
    if "Bidirectional" in name:
        return "BIDIRECTIONAL"
    if "ToClient" in name:
        return "SERVER_TO_CLIENT"
    if "ToServer" in name:
        return "CLIENT_TO_SERVER"
    if name in ("versioned", "optional", "executesOn"):
        return "CHAIN_MODIFIER"
    return "UNKNOWN_FROM_NAME"


def provider_hints(cf, method):
    """Bounded body evidence for PayloadProvider accessor methods."""
    hints = {"getstatic": [], "ldc_strings": [], "iconst": []}
    if not method["code"]:
        return hints
    for _off, op, idx in iter_instructions(method["code"]):
        if op in (0xB2,) and idx is not None:
            r = cf.ref(idx)
            if r and r[2]:
                hints["getstatic"].append(f"{r[1]}.{r[2]}")
        elif op == 0x12 and idx is not None and 0 < idx < len(cf.cp) and cf.cp[idx] and cf.cp[idx][0] == "string":
            s = cf.utf8(cf.cp[idx][1])
            if s is not None:
                hints["ldc_strings"].append(s)
        elif op in (0x03, 0x04):
            hints["iconst"].append("iconst_0" if op == 0x03 else "iconst_1")
    for k in hints:
        hints[k] = sorted(set(hints[k]))[:12]
    return hints


def payload_hints(cf, instrs, pos):
    """Back-scan a small window before an invoke for TYPE/CODEC hints."""
    out = []
    for off, op, idx in reversed(instrs[max(0, pos - 12):pos]):
        if idx is None:
            continue
        if op == 0xB2:
            r = cf.ref(idx)
            if r and r[2] in ("TYPE", "CODEC", "STREAM_CODEC"):
                out.append(f"getstatic {r[1]}.{r[2]}")
                break
        elif op == 0xBB:
            nm = cf.class_name(idx)
            if nm:
                out.append(f"new {nm}")
                break
    return out


def scan_jar(zf, jar_name, max_classes, max_class_bytes, stats, collect):
    """collect(cf, jar_name, entry) per parsed class; update stats."""
    count = 0
    for entry in sorted(zf.namelist()):
        if not entry.endswith(".class"):
            continue
        if entry.startswith("META-INF/versions/"):
            stats["skipped_multirelease"] += 1
            continue
        if max_classes and count >= max_classes:
            stats["classes_truncated_by_limit"] += 1
            continue
        info = zf.getinfo(entry)
        if info.file_size > max_class_bytes:
            stats["oversized_classes"] += 1
            continue
        try:
            cf = ClassFile(zf.read(entry))
        except Exception as e:  # bounded: record, keep scanning
            stats["parse_errors"] += 1
            if len(stats["parse_error_examples"]) < MAX_EXAMPLES:
                stats["parse_error_examples"].append(f"{jar_name}!{entry}: {e}")
            continue
        count += 1
        stats["classes_parsed"] += 1
        collect(cf, jar_name, entry)
    return count


def is_registrar_ref(r, kind="methodref"):
    return r and r[0] == kind and r[1] == REGISTRAR


def census(mods_dir, limit_jars, max_classes, max_class_bytes, highlights):
    jars = sorted(p for p in Path(mods_dir).glob("*.jar"))
    if limit_jars:
        jars = jars[:limit_jars]
    stats = {"jars_scanned": 0, "classes_parsed": 0, "parse_errors": 0,
             "parse_error_examples": [], "skipped_multirelease": 0,
             "oversized_classes": 0, "classes_truncated_by_limit": 0,
             "unreadable_jars": 0, "unreadable_examples": []}
    agg = {
        "direct_by_method": {},  # key -> {sites, jars:set, classes:set}
        "direct_sites": [],      # highlighted jars only (bounded detail)
        "acquisition_by_method": {},
        "networkregistry_sites": 0,
        "networkregistry_by_desc": Counter(),
        "definitions": {},       # (owner,name,desc) -> info
        "provider_impls": [],
        "per_jar": {},
        "cp_registrar_classes": 0, "cp_registrar_invoking_classes": 0,
        "ref_only_examples": [], "signature_only_classes": 0,
        "invokedynamic_sites_total": 0,
    }

    def bump(table, key, jar, cls):
        e = table.setdefault(key, {"sites": 0, "jars": set(), "classes": set()})
        e["sites"] += 1; e["jars"].add(jar); e["classes"].add(cls)

    def highlighted(jar):
        low = jar.lower()
        return any(h.lower() in low for h in highlights)

    def collect(cf, jar, entry):
        pj = agg["per_jar"].setdefault(jar, Counter())
        # --- control population: CP-level references (never counted as calls)
        cp_reg_refs = set()
        refs_targets = []
        for idx, e in enumerate(cf.cp):
            if e and e[0] == "methodref":
                r = cf.ref(idx)
                if r and r[1] in (REGISTRAR, NETWORK_REGISTRY):
                    cp_reg_refs.add((r[1], r[2], r[3]))
                    refs_targets.append(r)
        class_invokes_registrar = False
        if cp_reg_refs:
            agg["cp_registrar_classes"] += 1
            pj["cp_registrar_ref_classes"] += 1
        # --- provider implementations
        prov_ifaces = [i for i in cf.interfaces if "PayloadProvider" in (i or "")]
        if prov_ifaces:
            impl = {"jar": jar, "class": cf.internal_name,
                    "interfaces": prov_ifaces, "methods": {}}
            for m in cf.methods:
                if m["name"] in ("getFlow", "getVersion", "getSupportedProtocols",
                                 "isOptional", "getOptional", "getHandlerThread") and m["code"]:
                    impl["methods"][m["name"]] = provider_hints(cf, m)
            agg["provider_impls"].append(impl)
            pj["provider_impls"] += 1
        # --- per-method invoked sites
        for m in cf.methods:
            if not m["code"]:
                continue
            instrs = list(iter_instructions(m["code"]))
            preceding_reg_names = []
            entry_kinds = set()
            for pos, (off, op, idx) in enumerate(instrs):
                if op == 0xBA:
                    agg["invokedynamic_sites_total"] += 1
                    continue
                if op not in INVOKE_OPS or idx is None:
                    continue
                r = cf.ref(idx)
                if not r or r[0] != "methodref":
                    continue
                _, owner, name, desc = r
                if not owner or not name:
                    continue
                site = {"jar": jar, "class": cf.internal_name,
                        "method": f"{m['name']}{m['desc']}", "offset": off,
                        "invoke": INVOKE_OPS[op], "owner": owner,
                        "name": name, "desc": desc or ""}
                if owner == REGISTRAR:
                    class_invokes_registrar = True
                    entry_kinds.add("direct_registrar")
                    key = f"{name}{desc}"
                    bump(agg["direct_by_method"], key, jar, cf.internal_name)
                    pj["direct_registrar_sites"] += 1
                    if highlighted(jar):
                        agg["direct_sites"].append({**site,
                            "direction": direction_of(name, owner),
                            "optionality_evidence": (
                                "optional_method" if name == "optional" else
                                "preceding_optional_in_same_method" if "optional" in preceding_reg_names else
                                "none_in_same_method"),
                            "preceding_registrar_calls": list(preceding_reg_names),
                            "payload_hints": payload_hints(cf, instrs, pos)})
                    preceding_reg_names.append(name)
                elif owner == NETWORK_REGISTRY and name == "register":
                    entry_kinds.add("network_registry_register")
                    agg["networkregistry_sites"] += 1
                    agg["networkregistry_by_desc"][desc or ""] += 1
                    pj["networkregistry_register_sites"] += 1
                    if highlighted(jar):
                        agg["direct_sites"].append({**site,
                            "direction": direction_of(name, owner),
                            "optionality_evidence": "runtime_boolean_arg",
                            "preceding_registrar_calls": list(preceding_reg_names),
                            "payload_hints": payload_hints(cf, instrs, pos),
                            "kind": "network_registry_register"})
                elif desc and desc.rstrip().endswith(f"L{REGISTRAR};"):
                    entry_kinds.add("registrar_acquisition")
                    bump(agg["acquisition_by_method"], f"{owner}.{name}{desc}", jar, cf.internal_name)
                    pj["registrar_acquisition_sites"] += 1
                    if highlighted(jar):
                        agg["direct_sites"].append({**site, "kind": "registrar_acquisition",
                            "direction": direction_of(name, owner),
                            "payload_hints": payload_hints(cf, instrs, pos)})
            if entry_kinds:
                owner = cf.internal_name
                if not owner:
                    continue
                mdesc = m["desc"] or ""
                if REGISTER_EVENT in mdesc:
                    cls_kind = "event_handler_entry"
                elif REGISTRAR in mdesc:
                    cls_kind = "registrar_param_helper"
                elif "PayloadProvider" in mdesc:
                    cls_kind = "provider_param_helper"
                else:
                    cls_kind = "other_invoking_method"
                dkey = (owner, m["name"], mdesc)
                d = agg["definitions"].setdefault(dkey, {
                    "owner": owner, "name": m["name"], "desc": mdesc,
                    "classification": cls_kind, "entry_kinds": set(),
                    "jars": set(), "classes": set()})
                d["entry_kinds"] |= entry_kinds
                d["jars"].add(jar); d["classes"].add(owner)
                pj["entry_defining_methods"] += 1
        if cp_reg_refs:
            if class_invokes_registrar:
                agg["cp_registrar_invoking_classes"] += 1
            else:
                # mentions registrar/NetworkRegistry only in CP / signatures
                has_sig = any((REGISTRAR in (m["desc"] or "")) for m in cf.methods)
                if has_sig:
                    agg["signature_only_classes"] += 1
                if len(agg["ref_only_examples"]) < MAX_EXAMPLES:
                    agg["ref_only_examples"].append(
                        f"{jar}!{cf.internal_name}: cp_refs={sorted(cp_reg_refs)[:4]}")

    for jp in jars:
        try:
            zf = zipfile.ZipFile(jp)
        except Exception as e:
            stats["unreadable_jars"] += 1
            if len(stats["unreadable_examples"]) < MAX_EXAMPLES:
                stats["unreadable_examples"].append(f"{jp.name}: {e}")
            continue
        stats["jars_scanned"] += 1
        with zf:
            scan_jar(zf, jp.name, max_classes, max_class_bytes, stats, collect)

    # ---- pass 2: call sites of wrapper definitions + provider intake
    wrapper_targets = {k: v for k, v in agg["definitions"].items()}
    wrapper_calls = Counter()
    wrapper_callers = defaultdict(set)
    provider_intake_calls = Counter()
    helper_entry_calls = Counter()  # target desc takes PayloadRegistrar, body unknown here
    def collect2(cf, jar, entry):
        pj = agg["per_jar"].setdefault(jar, Counter())
        for m in cf.methods:
            if not m["code"]:
                continue
            for _off, op, idx in iter_instructions(m["code"]):
                if op not in INVOKE_OPS or idx is None:
                    continue
                r = cf.ref(idx)
                if not r or r[0] != "methodref" or not r[1] or not r[2]:
                    continue
                _, owner, name, desc = r
                desc = desc or ""
                if owner in (REGISTRAR, NETWORK_REGISTRY):
                    continue
                tkey = (owner, name, desc)
                if tkey in wrapper_targets:
                    wrapper_calls[tkey] += 1
                    wrapper_callers[tkey].add(jar)
                    pj["wrapper_call_sites"] += 1
                if "PayloadProvider" in desc:
                    provider_intake_calls[tkey] += 1
                    pj["provider_intake_sites"] += 1
                elif tkey not in wrapper_targets and REGISTRAR in desc.split(")", 1)[0]:
                    # param takes a registrar but no body was found in scanned jars
                    helper_entry_calls[tkey] += 1
                    pj["registrar_param_call_sites"] += 1
    for jp in jars:
        try:
            zf = zipfile.ZipFile(jp)
        except Exception:
            continue
        with zf:
            scan_jar(zf, jp.name, max_classes, max_class_bytes,
                     {"skipped_multirelease": 0, "oversized_classes": 0,
                      "classes_truncated_by_limit": 0, "classes_parsed": 0,
                      "parse_errors": 0, "parse_error_examples": []}, collect2)

    def ser_table(t):
        return {k: {"sites": v["sites"], "jars": sorted(v["jars"]),
                    "jar_count": len(v["jars"]), "class_count": len(v["classes"])}
                for k, v in sorted(t.items())}

    definitions = []
    for (owner, name, desc), d in sorted(wrapper_targets.items()):
        definitions.append({
            "owner": owner, "name": name, "desc": desc,
            "classification": d["classification"],
            "entry_kinds": sorted(d["entry_kinds"]),
            "jars": sorted(d["jars"]), "call_sites": wrapper_calls.get((owner, name, desc), 0),
            "caller_jars": sorted(wrapper_callers.get((owner, name, desc), set()))})
    result = {
        "meta": {**stats, "mods_dir": str(mods_dir),
                 "limit_jars": limit_jars or None,
                 "max_classes_per_jar": max_classes or None,
                 "max_class_bytes": max_class_bytes,
                 "highlights": highlights,
                 "registrar": REGISTRAR, "network_registry": NETWORK_REGISTRY},
        "totals": {
            "direct_registrar_sites": sum(v["sites"] for v in agg["direct_by_method"].values()),
            "direct_registrar_jars": len({j for v in agg["direct_by_method"].values() for j in v["jars"]}),
            "networkregistry_register_sites": agg["networkregistry_sites"],
            "acquisition_sites": sum(v["sites"] for v in agg["acquisition_by_method"].values()),
            "entry_defining_methods": len(definitions),
            "wrapper_call_sites": sum(wrapper_calls.values()),
            "provider_intake_sites": sum(provider_intake_calls.values()),
            "registrar_param_call_sites_unknown_body": sum(helper_entry_calls.values()),
            "provider_implementations": len(agg["provider_impls"]),
            "invokedynamic_sites_total": agg["invokedynamic_sites_total"],
        },
        "direct_by_method": ser_table(agg["direct_by_method"]),
        "acquisition_by_method": ser_table(agg["acquisition_by_method"]),
        "networkregistry_by_desc": dict(sorted(agg["networkregistry_by_desc"].items())),
        "definitions": definitions,
        "provider_intake_top": [
            {"target": f"{o}.{n}{d}", "sites": c}
            for (o, n, d), c in provider_intake_calls.most_common(40)],
        "registrar_param_unknown_body_top": [
            {"target": f"{o}.{n}{d}", "sites": c}
            for (o, n, d), c in helper_entry_calls.most_common(40)],
        "provider_implementations": sorted(
            agg["provider_impls"], key=lambda x: (x["jar"], x["class"] or "")),
        "control_reference_only": {
            "classes_with_registrar_or_networkregistry_cp_refs": agg["cp_registrar_classes"],
            "classes_actually_invoking_registrar": agg["cp_registrar_invoking_classes"],
            "classes_signature_only_registrar": agg["signature_only_classes"],
            "examples_ref_only_or_networkregistry_only": agg["ref_only_examples"]},
        "per_jar": {j: dict(sorted(c.items())) for j, c in sorted(agg["per_jar"].items())},
        "highlighted_sites": sorted(agg["direct_sites"],
            key=lambda s: (s["jar"], s["class"] or "", s["offset"])),
    }
    return result


def summarise(res):
    t, m = res["totals"], res["meta"]
    out = []
    out.append(f"jars={m['jars_scanned']} classes_parsed={m['classes_parsed']} "
               f"parse_errors={m['parse_errors']} skipped_multirelease={m['skipped_multirelease']} "
               f"oversized={m['oversized_classes']}")
    out.append(f"direct PayloadRegistrar invokes: sites={t['direct_registrar_sites']} jars={t['direct_registrar_jars']}")
    out.append(f"NetworkRegistry.register invokes: sites={t['networkregistry_register_sites']}")
    out.append(f"registrar acquisition invokes: sites={t['acquisition_sites']}")
    out.append(f"entry-defining methods={t['entry_defining_methods']} "
               f"(wrapper call sites={t['wrapper_call_sites']}, "
               f"provider-intake sites={t['provider_intake_sites']}, "
               f"provider implementations={t['provider_implementations']})")
    out.append("\nDominant direct PayloadRegistrar routes (name+desc | direction | sites | jars):")
    for key, v in sorted(res["direct_by_method"].items(),
                         key=lambda kv: (-kv[1]["jar_count"], -kv[1]["sites"], kv[0])):
        nm = key.split("(")[0]
        out.append(f"  {key} | {direction_of(nm, REGISTRAR)} | {v['sites']} | {v['jar_count']}")
    out.append("\nNetworkRegistry.register descriptors:")
    for k, c in res["networkregistry_by_desc"].items():
        out.append(f"  {k} x{c}")
    out.append("\nRegistrar acquisition methods:")
    for key, v in sorted(res["acquisition_by_method"].items(), key=lambda kv: -kv[1]["sites"]):
        out.append(f"  {key} | sites={v['sites']} jars={v['jar_count']}")
    out.append("\nWrapper definitions by classification:")
    by_cls = Counter(d["classification"] for d in res["definitions"])
    for k, c in sorted(by_cls.items()):
        out.append(f"  {k}: {c}")
    out.append("Top wrapper definitions by in-pack call sites:")
    for d in sorted(res["definitions"], key=lambda d: -d["call_sites"])[:15]:
        if d["call_sites"]:
            out.append(f"  {d['owner']}.{d['name']}{d['desc']} [{d['classification']}] "
                       f"calls={d['call_sites']} caller_jars={len(d['caller_jars'])} via={d['entry_kinds']}")
    out.append("\nProvider implementations (highlight jars first):")
    hl = [p for p in res["provider_implementations"]
          if any(h.lower() in p["jar"].lower() for h in m["highlights"])]
    for p in hl:
        out.append(f"  {p['jar']} {p['class']} implements {p['interfaces']}")
        for mn, hints in sorted(p["methods"].items()):
            out.append(f"    {mn}: {hints}")
    out.append("\nHighlighted jar registration sites:")
    for s in res["highlighted_sites"]:
        kind = s.get("kind", "direct_registrar")
        out.append(f"  [{kind}] {s['jar']} {s['class']}.{s['method']} @{s['offset']} "
                   f"-> {s['owner']}.{s['name']}{s['desc']} dir={s.get('direction')} "
                   f"opt={s.get('optionality_evidence')} hints={s.get('payload_hints')}")
    c = res["control_reference_only"]
    out.append(f"\nControl: classes with CP registrar/NetworkRegistry refs={c['classes_with_registrar_or_networkregistry_cp_refs']} "
               f"actually invoking registrar={c['classes_actually_invoking_registrar']} "
               f"signature-only={c['classes_signature_only_registrar']}")
    for e in c["examples_ref_only_or_networkregistry_only"][:10]:
        out.append(f"  ref: {e}")
    out.append(f"Unknowns: parse_errors={m['parse_errors']} {m['parse_error_examples'][:3]} "
               f"unreadable_jars={m['unreadable_jars']} multirelease_skipped={m['skipped_multirelease']} "
               f"invokedynamic_total={t['invokedynamic_sites_total']}")
    return "\n".join(out)


# ---- synthetic control (self-test): invoked vs mere reference ----------
def _utf8(s):
    b = s.encode()
    return b"\x01" + struct.pack(">H", len(b)) + b


def _class_bytes(body, extra_invoke=False):
    cp = [
        _utf8(REGISTRAR),                    #1
        b"\x07\x00\x01",                     #2 class registrar
        _utf8("playToClient"),               #3
        _utf8("(Lnet/minecraft/network/protocol/common/custom/CustomPacketPayload$Type;"
              f"Lnet/neoforged/neoforge/network/handling/IPayloadHandler;)L{REGISTRAR};"),  #4
        b"\x0c\x00\x03\x00\x04",             #5 nat 3,4
        b"\x0b\x00\x02\x00\x05",             #6 InterfaceMethodref class=2 nat=5
        _utf8("Code"),                       #7
        _utf8("Synth"),                      #8
        b"\x07\x00\x08",                     #9 class Synth
        _utf8("java/lang/Object"),           #10
        b"\x07\x00\x0a",                     #11 class Object
        _utf8("foo"),                        #12
        _utf8("()V"),                        #13
    ]
    if extra_invoke:
        code = b"\x01\xb9\x00\x06\x01\x00\x57\xb1"  # aconst_null; invokeinterface #6,1; pop; return
    else:
        code = b"\xb1"                       # return (CP ref present, never invoked)
    method = struct.pack(">HHHH", 0x0009, 12, 13, 1) + struct.pack(">HI", 7, 12 + len(code)) \
        + struct.pack(">HHI", 2, 1, len(code)) + code + struct.pack(">H", 0)
    out = b"\xca\xfe\xba\xbe" + struct.pack(">HH", 0, 52) + struct.pack(">H", len(cp) + 1) \
        + b"".join(cp) + struct.pack(">HHH", 0x0021, 9, 11) + struct.pack(">H", 0) \
        + struct.pack(">H", 0) + struct.pack(">H", 1) + method + struct.pack(">H", 0)
    return out


def self_test():
    inv = ClassFile(_class_bytes(None, True))
    ref = ClassFile(_class_bytes(None, False))
    # invoked: bytecode scan must find playToClient on REGISTRAR
    def invocations(cf):
        found = []
        for m in cf.methods:
            for _o, op, idx in iter_instructions(m["code"]):
                if op in INVOKE_OPS and idx:
                    r = cf.ref(idx)
                    if r:
                        found.append(r)
        return found
    got = invocations(inv)
    assert any(r[1] == REGISTRAR and r[2] == "playToClient" for r in got), got
    # control: identical CP reference, no invocation => must yield none
    got_ref = invocations(ref)
    assert not any(r[1] == REGISTRAR for r in got_ref), got_ref
    # classification helpers
    assert direction_of("playToClient", REGISTRAR) == "SERVER_TO_CLIENT"
    assert direction_of("commonToServer", REGISTRAR) == "CLIENT_TO_SERVER"
    assert direction_of("playBidirectional", REGISTRAR) == "BIDIRECTIONAL"
    assert direction_of("optional", REGISTRAR) == "CHAIN_MODIFIER"
    print("self-test PASS: invoked playToClient proven; reference-only control excluded")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("mods_dir", nargs="?", help="directory of mod jars (read-only)")
    ap.add_argument("--json-out", help="write full census JSON here")
    ap.add_argument("--limit-jars", type=int, default=0)
    ap.add_argument("--max-classes-per-jar", type=int, default=0)
    ap.add_argument("--max-class-bytes", type=int, default=4_000_000)
    ap.add_argument("--highlight", action="append", default=[],
                    help="jar filename substring for detailed sites (repeatable)")
    ap.add_argument("--self-test", action="store_true")
    a = ap.parse_args(argv)
    if a.self_test:
        self_test()
        return 0
    if not a.mods_dir:
        ap.error("mods_dir required (or --self-test)")
    highlights = a.highlight or ["apotheosis", "placebo"]
    res = census(a.mods_dir, a.limit_jars, a.max_classes_per_jar,
                 a.max_class_bytes, highlights)
    print(summarise(res))
    if a.json_out:
        Path(a.json_out).write_text(json.dumps(res, indent=1, sort_keys=True), encoding="utf-8")
        print(f"\nJSON written: {a.json_out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
