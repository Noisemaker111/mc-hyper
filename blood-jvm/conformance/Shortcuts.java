import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.util.Arrays;
import java.util.Random;
import java.util.zip.*;

/** The calls and instructions the VM answers for compiled code without leaving it, each on its ordinary and its odd cases. */
public class Shortcuts {
    enum Side { LEFT, RIGHT }
    record Point(int x, double y, float z, boolean on, long far, char c, String name, Side side, Object any, int[] cells) {}
    record Pair<A, B>(A a, B b) {}
    record Nothing() {}

    static String text(int seed, int n) {
        StringBuilder out = new StringBuilder();
        for (int i = 0; i < n; i++) out.append((char) ('a' + (seed * 31 + i * 7) % 26));
        return out.toString();
    }

    /** Cuts fall between characters: the VM's text cannot hold half a surrogate pair. */
    static long strings(int round) {
        long sum = 0;
        String[] sources = {text(round, round % 40), "", "caf\u00e9" + round, "\u65e5\u672c" + round, "\ud83d\ude00\ud83d\ude00" + round, "\u0080", "\u007f"};
        for (String s : sources) {
            StringBuilder builder = new StringBuilder(s).append(round).append('-');
            StringBuffer buffer = new StringBuffer(s).append(round);
            char[] chars = s.toCharArray();
            String a = new String(builder), b = buffer.toString(), c = new String(chars), d = new String(chars, 0, chars.length & ~1);
            sum = sum * 31 + a.hashCode() + b.length() * 3L + c.hashCode() * 7L + d.hashCode();
            CharSequence view = s;
            for (int from = 0; from <= view.length(); from += 2)
                sum += view.subSequence(from, view.length()).toString().hashCode() + view.subSequence(from, view.length()).length();
            Comparable<String> compared = s;
            sum += (compared.equals(c) ? 1 : 0) + (compared.equals(null) ? 2 : 0) + (compared.equals(builder) ? 4 : 0);
            builder.setLength(builder.length() & ~3);
            sum += builder.toString().hashCode() + builder.substring(0, builder.length() & ~1).hashCode();
            CharSequence building = builder;
            sum += building.subSequence(0, building.length() & 2).toString().hashCode();
        }
        return sum;
    }

    static int compared(Comparable<?>[] left, Object[] right) {
        int same = 0;
        for (Comparable<?> l : left) for (Object r : right) if (l.equals(r)) same++;
        return same;
    }

    static long records(int round) {
        int[] cells = {round};
        Point p = new Point(round, round / 3.0, round % 5 == 0 ? Float.NaN : -0.0f, round % 2 == 0, 1L << (round % 60), (char) round, text(round, 5), null, round, cells);
        Point q = new Point(round, round / 3.0, round % 5 == 0 ? Float.NaN : -0.0f, round % 2 == 0, 1L << (round % 60), (char) round, text(round, 5), null, round, cells);
        Point far = new Point(round, round / 3.0, 0.0f, round % 2 == 0, 1L << (round % 60), (char) round, text(round, 5), null, round, cells);
        Pair<Object, Object> nested = new Pair<>(new Pair<>(round, "x"), new Pair<>(null, 2.5));
        long sum = nested.hashCode() + new Nothing().hashCode();
        sum = sum * 31 + (p.equals(q) ? 1 : 0) + (p.equals(far) ? 2 : 0) + (p.equals(null) ? 4 : 0) + (p.equals("p") ? 8 : 0);
        sum = sum * 31 + (nested.equals(new Pair<>(new Pair<>(round, "x"), new Pair<>(null, 2.5))) ? 1 : 0);
        Pair<Object, Object> plain = new Pair<>(Double.NaN, (short) round);
        return sum * 31 + plain.hashCode() + new Pair<>(true, 'c').hashCode() + nested.toString().hashCode();
    }

    static int depth;
    static synchronized int locked(Object lock, int n) {
        synchronized (lock) {
            depth++;
            if (n == 0) throw new IllegalStateException("at " + depth);
            return locked(lock, n - 1) + 1;
        }
    }

    static long arrays(int round) {
        long sum = 0;
        for (int n = 0; n < 70; n += 1 + round % 7) {
            byte[] b = new byte[n]; char[] c = new char[n]; int[] i = new int[n]; long[] l = new long[n];
            double[] d = new double[n]; float[] f = new float[n]; short[] s = new short[n]; boolean[] z = new boolean[n]; String[] t = new String[n];
            for (int k = 0; k < n; k++) { sum += b[k] + c[k] + i[k] + l[k] + (long) d[k] + (long) f[k] + s[k] + (z[k] ? 1 : 0) + (t[k] == null ? 0 : 1); b[k] = (byte) k; c[k] = (char) k; t[k] = "" + k; }
            sum = sum * 31 + Arrays.hashCode(Arrays.copyOf(b, n * 2 + 1)) + Arrays.hashCode(Arrays.copyOf(b, n / 2)) + Arrays.hashCode(Arrays.copyOf(c, n + 3)) + Arrays.hashCode(Arrays.copyOf(t, n + 2)) + Arrays.hashCode(t.clone());
        }
        Object[] mixed = new Integer[] {1, 2, 3};
        return sum + Arrays.copyOf(mixed, 5).getClass().getName().hashCode() + mixed.clone().getClass().getName().hashCode();
    }

    static long zips(byte[] plain, int outSize, int inSize) throws Exception {
        CRC32 crc = new CRC32();
        for (int at = 0; at < plain.length; at += 777) crc.update(plain, at, Math.min(777, plain.length - at));
        long sum = crc.getValue();
        Deflater deflater = new Deflater(6, true);
        ByteArrayOutputStream packed = new ByteArrayOutputStream();
        try (DeflaterOutputStream out = new DeflaterOutputStream(packed, deflater, outSize)) {
            for (int at = 0; at < plain.length; at += inSize) out.write(plain, at, Math.min(inSize, plain.length - at));
        }
        sum = sum * 31 + deflater.getTotalIn() + deflater.getTotalOut() * 7L;
        byte[] back = new InflaterInputStream(new ByteArrayInputStream(packed.toByteArray()), new Inflater(true), inSize).readAllBytes();
        Inflater bad = new Inflater();
        bad.setInput(new byte[] {1, 2, 3, 4, 5}, 1, 3);
        try { bad.inflate(new byte[10], 2, 5); } catch (DataFormatException e) { sum += e.getMessage().hashCode(); }
        ByteArrayOutputStream jar = new ByteArrayOutputStream();
        try (ZipOutputStream out = new ZipOutputStream(jar)) {
            for (int k = 0; k < 3; k++) { ZipEntry entry = new ZipEntry("e" + k); entry.setTime(0); out.putNextEntry(entry); out.write(plain, 0, plain.length / (k + 1)); out.closeEntry(); }
        }
        try (ZipInputStream in = new ZipInputStream(new ByteArrayInputStream(jar.toByteArray()))) {
            for (ZipEntry e; (e = in.getNextEntry()) != null; ) sum = sum * 31 + in.readAllBytes().length + e.getName().hashCode();
        }
        Adler32 adler = new Adler32();
        adler.update(back, 1, back.length - 1);
        return sum * 31 + adler.getValue() + (Arrays.equals(plain, back) ? 1 : 0);
    }

    public static void main(String[] args) throws Exception {
        StringBuilder said = new StringBuilder("R:");
        Comparable<?>[] left = {1, 2L, "a", true, 'c', (byte) 1, (short) 1, 1.0, 1.0f, Side.LEFT};
        Object[] right = {1, 1L, 2L, "a", "b", true, false, 'c', (byte) 1, (short) 1, 1.0, Double.NaN, 1.0f, Side.LEFT, Side.RIGHT, null};
        long s = 0, r = 0, a = 0;
        int c = 0, m = 0;
        for (int round = 0; round < 6000; round++) {
            s = s * 31 + strings(round);
            r = r * 31 + records(round);
            c += compared(left, right);
            if (round % 4 == 0) a = a * 31 + arrays(round);
            depth = 0;
            try { locked(round % 2 == 0 ? Shortcuts.class : "lock", round % 5); } catch (IllegalStateException e) { m += e.getMessage().length() + depth; }
        }
        said.append(" ").append("" + s + " " + r + " " + c + " " + a + " " + m + " " + Thread.holdsLock(Shortcuts.class) + Thread.holdsLock("lock"));
        try { new String((char[]) null); } catch (NullPointerException e) { said.append(" ").append("null chars"); }
        try { new String(new char[3], 2, 2); } catch (StringIndexOutOfBoundsException e) { said.append(" ").append(e.getMessage()); }
        try { ((CharSequence) "abc").subSequence(2, 1); } catch (StringIndexOutOfBoundsException e) { said.append(" ").append(e.getMessage()); }
        byte[] plain = new byte[200_000];
        Random random = new Random(5);
        for (int i = 0; i < plain.length; i++) plain[i] = (byte) (random.nextInt(4) == 0 ? random.nextInt() : i / 100);
        said.append(" ").append(zips(plain, 512, 8192) + " " + zips(plain, 17, 100_000) + " " + zips(plain, 60_000, 33));
        throw new RuntimeException(said.toString());
    }
}
