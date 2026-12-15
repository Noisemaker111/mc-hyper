// Byte-for-byte port of tools/map/bytecode.ts shapeHash(): computes a 16-hex-char SHA-256 hash of a method's
// normalized bytecode (constant-pool indices expanded to symbolic refs/constants, branch offsets relative) so
// Server Map rows verify post-mixin bytecode shape at class load time and fail closed on any change.
package mchyper.map;

import java.nio.charset.Charset;
import java.security.MessageDigest;

public final class ShapeHash {
    private static final Charset UTF8 = Charset.forName("UTF-8");
    private static final int[] LEN = new int[256];
    static {
        for (int i = 0; i < 256; i++) LEN[i] = 1;
        int[] len2 = {16, 18, 21, 22, 23, 24, 25, 54, 55, 56, 57, 58, 169, 188};
        for (int op : len2) LEN[op] = 2;
        int[] len3 = {17, 19, 20, 132, 178, 179, 180, 181, 182, 183, 184, 187, 189, 192, 193, 198, 199, 168, 167};
        for (int op : len3) LEN[op] = 3;
        for (int op = 153; op <= 166; op++) LEN[op] = 3;
        LEN[197] = 4;
        LEN[185] = 5;
        LEN[186] = 5;
        LEN[200] = 5;
        LEN[201] = 5;
    }

    private ShapeHash() {}

    /** Returns the 16-hex-char shapeHash of (methodName, methodDesc) in classBytes, or null if absent/abstract. */
    public static String ofMethod(byte[] classBytes, String methodName, String methodDesc) {
        if (classBytes == null || classBytes.length < 10) return null;
        if (i32(classBytes, 0) != 0xCAFEBABE) return null;
        int cpCount = u16(classBytes, 8);
        int[] tags = new int[cpCount];
        int[] off = new int[cpCount];
        int p = 10;
        for (int i = 1; i < cpCount; i++) {
            int tag = classBytes[p++] & 0xFF;
            tags[i] = tag;
            off[i] = p;
            switch (tag) {
                case 1: p += 2 + u16(classBytes, p); break;
                case 7: case 8: case 16: case 19: case 20: p += 2; break;
                case 15: p += 3; break;
                case 3: case 4: case 9: case 10: case 11: case 12: case 17: case 18: p += 4; break;
                case 5: case 6: p += 8; i++; break;
                default: return null;
            }
        }
        // access, this, super, interfaces
        p += 6;
        int ifaces = u16(classBytes, p);
        p += 2 + 2 * ifaces;
        // fields
        int fields = u16(classBytes, p);
        p += 2;
        for (int i = 0; i < fields; i++) {
            p += 6;
            int attrs = u16(classBytes, p);
            p += 2;
            for (int a = 0; a < attrs; a++) {
                p += 2;
                int len = i32(classBytes, p);
                p += 4 + len;
            }
        }
        // methods
        int methods = u16(classBytes, p);
        p += 2;
        for (int i = 0; i < methods; i++) {
            int nameIdx = u16(classBytes, p + 2);
            int descIdx = u16(classBytes, p + 4);
            boolean match = methodName.equals(utf8(classBytes, tags, off, nameIdx))
                && methodDesc.equals(utf8(classBytes, tags, off, descIdx));
            p += 6;
            int attrs = u16(classBytes, p);
            p += 2;
            for (int a = 0; a < attrs; a++) {
                int attrName = u16(classBytes, p);
                int attrLen = i32(classBytes, p + 2);
                int body = p + 6;
                if (match && "Code".equals(utf8(classBytes, tags, off, attrName))) {
                    int codeLen = i32(classBytes, body + 4);
                    return hashCode(classBytes, tags, off, body + 8, codeLen);
                }
                p = body + attrLen;
            }
            if (match) return null; // abstract or native
        }
        return null;
    }

    private static String hashCode(byte[] b, int[] tags, int[] off, int start, int len) {
        StringBuilder sb = new StringBuilder(len * 4);
        int pc = 0;
        boolean first = true;
        while (pc < len) {
            if (!first) sb.append(';');
            first = false;
            int pos = start + pc;
            int op = b[pos] & 0xFF;
            int ilen = insnLength(b, start, pc);
            sb.append(op);
            if (op == 18) {
                sb.append(constant(b, tags, off, b[pos + 1] & 0xFF));
            } else if (op == 19 || op == 20 || (op >= 178 && op <= 184) || op == 187 || op == 189 || op == 192 || op == 193) {
                int idx = u16(b, pos + 1);
                int t = tags[idx];
                if (t == 9 || t == 10 || t == 11) sb.append(ref(b, tags, off, idx));
                else sb.append(constant(b, tags, off, idx));
            } else if (op == 185) {
                sb.append(ref(b, tags, off, u16(b, pos + 1)));
            } else if (op == 186) {
                sb.append(constant(b, tags, off, u16(b, pos + 1)));
            } else if (op == 197) {
                sb.append(constant(b, tags, off, u16(b, pos + 1))).append(b[pos + 3] & 0xFF);
            } else if ((op >= 153 && op <= 168) || op == 198 || op == 199 || op == 200 || op == 201 || op == 170 || op == 171) {
                sb.append(':');
                appendTargetDeltas(sb, b, start, pc, op);
            } else {
                for (int k = 1; k < ilen; k++) sb.append(',').append(b[pos + k] & 0xFF);
            }
            pc += ilen;
        }
        try {
            MessageDigest md = MessageDigest.getInstance("SHA-256");
            byte[] dig = md.digest(sb.toString().getBytes(UTF8));
            char[] hex = new char[16];
            final char[] lut = "0123456789abcdef".toCharArray();
            for (int i = 0; i < 8; i++) {
                hex[i * 2] = lut[(dig[i] >>> 4) & 0xF];
                hex[i * 2 + 1] = lut[dig[i] & 0xF];
            }
            return new String(hex);
        } catch (Exception e) {
            throw new RuntimeException(e);
        }
    }

    private static int insnLength(byte[] b, int start, int pc) {
        int op = b[start + pc] & 0xFF;
        if (op == 170) {
            int p = (pc + 4) & ~3;
            int lo = i32(b, start + p + 4), hi = i32(b, start + p + 8);
            return p - pc + 12 + 4 * (hi - lo + 1);
        }
        if (op == 171) {
            int p = (pc + 4) & ~3;
            return p - pc + 8 + 8 * i32(b, start + p + 4);
        }
        if (op == 196) return (b[start + pc + 1] & 0xFF) == 132 ? 6 : 4;
        return LEN[op];
    }

    private static void appendTargetDeltas(StringBuilder sb, byte[] b, int start, int pc, int op) {
        int pos = start + pc;
        if ((op >= 153 && op <= 168) || op == 198 || op == 199) {
            sb.append(i16(b, pos + 1));
        } else if (op == 200 || op == 201) {
            sb.append(i32(b, pos + 1));
        } else if (op == 170) {
            int p = (pc + 4) & ~3;
            int lo = i32(b, start + p + 4), hi = i32(b, start + p + 8);
            sb.append(i32(b, start + p));
            for (int i = 0; i <= hi - lo; i++) sb.append(',').append(i32(b, start + p + 12 + 4 * i));
        } else if (op == 171) {
            int p = (pc + 4) & ~3;
            int n = i32(b, start + p + 4);
            sb.append(i32(b, start + p));
            for (int i = 0; i < n; i++) sb.append(',').append(i32(b, start + p + 12 + 8 * i));
        }
    }

    private static String ref(byte[] b, int[] tags, int[] off, int idx) {
        int o = off[idx];
        int cls = u16(b, o);
        int nt = off[u16(b, o + 2)];
        return name(b, tags, off, cls) + "." + utf8(b, tags, off, u16(b, nt)) + utf8(b, tags, off, u16(b, nt + 2));
    }

    private static String name(byte[] b, int[] tags, int[] off, int idx) {
        return utf8(b, tags, off, u16(b, off[idx]));
    }

    private static String constant(byte[] b, int[] tags, int[] off, int idx) {
        int t = tags[idx], o = off[idx];
        switch (t) {
            case 1: return utf8(b, tags, off, idx);
            case 3: return "i" + i32(b, o);
            case 4: return "f" + jsDouble(Float.intBitsToFloat(i32(b, o)));
            case 5: return "l" + i64(b, o);
            case 6: return "d" + jsDouble(Double.longBitsToDouble(i64(b, o)));
            case 7: return "c" + name(b, tags, off, idx);
            case 8: return "s" + name(b, tags, off, idx);
            case 15: return "h" + (b[o] & 0xFF) + ":" + ref(b, tags, off, u16(b, o + 1));
            case 16: return "t" + name(b, tags, off, idx);
            case 17: {
                int nt = off[u16(b, o + 2)];
                return "y" + utf8(b, tags, off, u16(b, nt)) + utf8(b, tags, off, u16(b, nt + 2));
            }
            default: return "?" + t;
        }
    }

    private static String jsDouble(double d) {
        if (Double.isNaN(d)) return "NaN";
        if (Double.isInfinite(d)) return d > 0 ? "Infinity" : "-Infinity";
        if (d == 0.0) return "0";
        if (d == Math.rint(d) && Math.abs(d) < 1e15) return Long.toString((long) d);
        return Double.toString(d);
    }

    private static String utf8(byte[] b, int[] tags, int[] off, int idx) {
        int o = off[idx];
        int len = u16(b, o);
        int start = o + 2, end = start + len;
        StringBuilder sb = new StringBuilder(len);
        for (int i = start; i < end;) {
            int c = b[i] & 0xFF;
            if (c < 0x80) { sb.append((char) c); i++; }
            else if ((c & 0xE0) == 0xC0) { sb.append((char) (((c & 0x1F) << 6) | (b[i + 1] & 0x3F))); i += 2; }
            else { sb.append((char) (((c & 0x0F) << 12) | ((b[i + 1] & 0x3F) << 6) | (b[i + 2] & 0x3F))); i += 3; }
        }
        return sb.toString();
    }

    private static int u16(byte[] b, int o) { return ((b[o] & 0xFF) << 8) | (b[o + 1] & 0xFF); }
    private static int i16(byte[] b, int o) { return (short) u16(b, o); }
    private static int i32(byte[] b, int o) {
        return ((b[o] & 0xFF) << 24) | ((b[o + 1] & 0xFF) << 16) | ((b[o + 2] & 0xFF) << 8) | (b[o + 3] & 0xFF);
    }
    private static long i64(byte[] b, int o) { return (((long) i32(b, o)) << 32) | (i32(b, o + 4) & 0xFFFFFFFFL); }
}
