import java.math.BigInteger;
import java.nio.ByteBuffer;
import java.security.MessageDigest;
import java.util.Arrays;
import java.util.HexFormat;
import java.util.Random;
import javax.crypto.Cipher;
import javax.crypto.spec.GCMParameterSpec;
import javax.crypto.spec.IvParameterSpec;
import javax.crypto.spec.SecretKeySpec;

/** The encryption and big-number loops the VM has bodies of its own for: every key size, length and carry. */
public class Ciphers {
    static final MessageDigest all = digest();

    static MessageDigest digest() {
        try { return MessageDigest.getInstance("SHA-256"); } catch (Exception e) { throw new RuntimeException(e); }
    }

    static final StringBuilder said = new StringBuilder();

    static void say(String s) { said.append(s).append('|'); }

    static String of(byte[] b) { return HexFormat.of().formatHex(b, 0, Math.min(b.length, 20)) + "/" + b.length; }

    static byte[] bytes(Random r, int n) { byte[] b = new byte[n]; r.nextBytes(b); return b; }

    public static void main(String[] args) throws Exception {
        Random r = new Random(20261226L);
        for (int key : new int[] {16, 24, 32}) {
            for (int n : new int[] {0, 1, 15, 16, 17, 31, 32, 255, 768, 4099, 40000}) {
                SecretKeySpec k = new SecretKeySpec(bytes(r, key), "AES");
                byte[] iv = bytes(r, n % 3 == 0 ? 12 : 16), text = bytes(r, n), aad = bytes(r, n % 40);
                Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
                c.init(Cipher.ENCRYPT_MODE, k, new GCMParameterSpec(128, iv));
                c.updateAAD(aad);
                byte[] sealed = c.doFinal(text);
                c.init(Cipher.DECRYPT_MODE, k, new GCMParameterSpec(128, iv));
                c.updateAAD(aad);
                byte[] half = c.update(sealed, 0, sealed.length / 2), rest = c.doFinal(sealed, sealed.length / 2, sealed.length - sealed.length / 2);
                byte[] back = Arrays.copyOf(half == null ? new byte[0] : half, n);
                System.arraycopy(rest, 0, back, n - rest.length, rest.length);
                say("gcm " + key + " " + of(sealed) + " " + Arrays.equals(back, text));
                all.update(sealed);
                sealed[sealed.length - 1] ^= 1;
                c.init(Cipher.DECRYPT_MODE, k, new GCMParameterSpec(128, iv));
                try { c.updateAAD(aad); c.doFinal(sealed); say("accepted"); } catch (Exception e) { say(e.toString()); }
                // A buffer encrypted onto itself, as TLS records are.
                ByteBuffer same = ByteBuffer.allocate(n + 16);
                same.put(text).flip();
                c.init(Cipher.ENCRYPT_MODE, k, new GCMParameterSpec(128, bytes(r, 12)));
                c.doFinal(same.duplicate(), same.duplicate().clear());
                all.update(same.array());
                for (String mode : new String[] {"CTR/NoPadding", "CBC/PKCS5Padding"}) {
                    Cipher s = Cipher.getInstance("AES/" + mode);
                    // A counter one step from carrying through all its bytes.
                    byte[] start = new byte[16];
                    Arrays.fill(start, (byte) -1);
                    s.init(Cipher.ENCRYPT_MODE, k, new IvParameterSpec(start));
                    byte[] a = s.update(text, 0, n / 3), b = s.doFinal(text, n / 3, n - n / 3);
                    if (a != null) all.update(a);
                    all.update(b);
                    say(mode + " " + of(b));
                }
            }
        }
        BigInteger sum = BigInteger.ONE;
        for (int bits = 1; bits < 5000; bits = bits * 3 / 2 + 7) {
            BigInteger a = new BigInteger(bits, r), b = new BigInteger(bits / 2 + 40, r), m = new BigInteger(bits + 3, r).setBit(0).setBit(bits + 2);
            sum = sum.add(a.multiply(b)).xor(a.multiply(a)).add(a.modPow(b.shiftRight(bits / 3), m));
            say("big " + bits + " " + Integer.toHexString(a.multiply(b).hashCode()) + " " + Integer.toHexString(a.modPow(b, m).hashCode()));
        }
        BigInteger full = BigInteger.ONE.shiftLeft(2048).subtract(BigInteger.ONE);
        all.update(sum.toByteArray());
        all.update(full.multiply(full).toByteArray());
        throw new RuntimeException("R:" + said + HexFormat.of().formatHex(all.digest()));
    }
}
