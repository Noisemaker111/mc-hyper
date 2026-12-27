import java.nio.ByteBuffer;
import java.security.MessageDigest;
import javax.crypto.Cipher;
import javax.crypto.spec.*;

/** MB/s of each cipher and digest kernel and of copies between arrays and direct buffers; not a conformance case. */

public class CipherSpeed {
    interface Body { void run() throws Exception; }
    static StringBuilder out = new StringBuilder();
    static void time(String name, long bytes, Body b) throws Exception {
        b.run();
        long best = Long.MAX_VALUE;
        for (int i = 0; i < 5; i++) { long t = System.nanoTime(); b.run(); best = Math.min(best, System.nanoTime() - t); }
        out.append(name).append(' ').append(bytes * 1000 / best).append(" MB/s; ");
    }
    public static void main(String[] a) throws Exception {
        byte[] data = new byte[4 << 20], to = new byte[(4 << 20) + 16];
        for (int i = 0; i < data.length; i += 7) data[i] = (byte) (i * 31);
        for (String d : new String[] {"SHA-1", "SHA-256", "MD5", "SHA-512"}) {
            MessageDigest m = MessageDigest.getInstance(d);
            time(d, data.length, () -> { m.update(data); m.digest(); });
            time(d + "/8K", data.length, () -> { for (int i = 0; i < data.length; i += 8192) m.update(data, i, 8192); m.digest(); });
        }
        SecretKeySpec k = new SecretKeySpec(new byte[16], "AES");
        Cipher ctr = Cipher.getInstance("AES/CTR/NoPadding");
        ctr.init(Cipher.ENCRYPT_MODE, k, new IvParameterSpec(new byte[16]));
        time("CTR", data.length, () -> ctr.update(data, 0, data.length, to));
        int[] iv = {0};
        Cipher g = Cipher.getInstance("AES/GCM/NoPadding");
        time("GHASH", data.length, () -> { g.init(Cipher.ENCRYPT_MODE, k, new GCMParameterSpec(128, iv(iv[0]++))); g.updateAAD(data); g.doFinal(); });
        byte[] record = new byte[16384];
        g.init(Cipher.ENCRYPT_MODE, k, new GCMParameterSpec(128, iv(1 << 20)));
        byte[] sealed = g.doFinal(record);
        time("GCM open 16K", 64 * 16384, () -> { for (int i = 0; i < 64; i++) { g.init(Cipher.DECRYPT_MODE, k, new GCMParameterSpec(128, iv(1 << 20))); g.doFinal(sealed, 0, sealed.length, to); } });
        ByteBuffer direct = ByteBuffer.allocateDirect(data.length);
        time("direct put", data.length, () -> { direct.clear(); direct.put(data); });
        time("direct get", data.length, () -> { direct.clear(); direct.get(to, 0, data.length); });
        throw new RuntimeException("R:" + out);
    }
    static byte[] iv(int n) { byte[] b = new byte[12]; b[0] = (byte) n; b[1] = (byte) (n >> 8); b[2] = (byte) (n >> 16); return b; }
}
