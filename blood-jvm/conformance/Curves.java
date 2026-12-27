import java.math.BigInteger;
import java.security.KeyFactory;
import java.security.KeyPair;
import java.security.KeyPairGenerator;
import java.security.MessageDigest;
import java.security.PrivateKey;
import java.security.PublicKey;
import java.security.SecureRandom;
import java.security.Signature;
import java.security.interfaces.ECPublicKey;
import java.security.interfaces.XECPublicKey;
import java.security.spec.ECGenParameterSpec;
import java.security.spec.ECParameterSpec;
import java.security.spec.ECPoint;
import java.security.spec.ECPrivateKeySpec;
import java.security.spec.ECPublicKeySpec;
import java.security.spec.NamedParameterSpec;
import java.security.spec.XECPrivateKeySpec;
import java.security.spec.XECPublicKeySpec;
import java.util.Arrays;
import java.util.HexFormat;
import java.util.Random;
import javax.crypto.KeyAgreement;

/** Keys, agreements and signatures on every curve the JDK has, and runs of blocks through every digest. */
public class Curves {
    static final StringBuilder said = new StringBuilder();

    static void say(String s) { said.append(s).append('|'); }

    static String of(byte[] b) { return HexFormat.of().formatHex(b); }

    /** The same "random" numbers in every run. */
    static final class Fixed extends SecureRandom {
        final Random r;
        Fixed(long seed) { r = new Random(seed); }
        @Override public void nextBytes(byte[] bytes) { if (r != null) r.nextBytes(bytes); }
    }

    static byte[] agree(String how, PrivateKey mine, PublicKey theirs) throws Exception {
        KeyAgreement a = KeyAgreement.getInstance(how);
        a.init(mine);
        a.doPhase(theirs, true);
        return a.generateSecret();
    }

    static void curve(String name, String hash) throws Exception {
        KeyPairGenerator make = KeyPairGenerator.getInstance("EC");
        make.initialize(new ECGenParameterSpec(name), new Fixed(7));
        KeyPair a = make.generateKeyPair(), b = make.generateKeyPair();
        ECPoint w = ((ECPublicKey) a.getPublic()).getW();
        say(name + " " + w.getAffineX().toString(16) + " " + w.getAffineY().toString(16));
        byte[] one = agree("ECDH", a.getPrivate(), b.getPublic());
        say(of(one) + " " + Arrays.equals(one, agree("ECDH", b.getPrivate(), a.getPublic())));
        ECParameterSpec curve = ((ECPublicKey) a.getPublic()).getParams();
        KeyFactory keys = KeyFactory.getInstance("EC");
        BigInteger n = curve.getOrder();
        // The scalars whose sums meet the same point twice, or none.
        for (BigInteger k : new BigInteger[] {BigInteger.ONE, BigInteger.TWO, BigInteger.valueOf(15), BigInteger.valueOf(16), BigInteger.valueOf(17),
                n.shiftRight(1), n.subtract(BigInteger.TWO), n.subtract(BigInteger.ONE)}) {
            PrivateKey p = keys.generatePrivate(new ECPrivateKeySpec(k, curve));
            say(of(agree("ECDH", p, keys.generatePublic(new ECPublicKeySpec(curve.getGenerator(), curve)))) + of(agree("ECDH", p, b.getPublic())));
        }
        try {
            agree("ECDH", a.getPrivate(), keys.generatePublic(new ECPublicKeySpec(new ECPoint(w.getAffineX(), w.getAffineY().add(BigInteger.ONE)), curve)));
            say("a point off the curve");
        } catch (Exception e) { say(e.toString()); }
        byte[] text = name.repeat(9).getBytes();
        Signature s = Signature.getInstance(hash + "withECDSAinP1363Format");
        s.initSign(a.getPrivate(), new Fixed(8));
        s.update(text);
        byte[] signed = s.sign();
        say(of(signed));
        for (int change = 0; change < 3; change++) {
            if (change == 1) text[3]++;
            if (change == 2) { text[3]--; signed[signed.length - 1] ^= 1; }
            s.initVerify(a.getPublic());
            s.update(text);
            say("signed " + s.verify(signed));
        }
    }

    static void ladder(String name, int size) throws Exception {
        KeyPairGenerator make = KeyPairGenerator.getInstance(name);
        make.initialize(new NamedParameterSpec(name), new Fixed(9));
        KeyPair a = make.generateKeyPair(), b = make.generateKeyPair();
        say(name + " " + ((XECPublicKey) a.getPublic()).getU().toString(16));
        byte[] one = agree(name, a.getPrivate(), b.getPublic());
        say(of(one) + " " + Arrays.equals(one, agree(name, b.getPrivate(), a.getPublic())));
        KeyFactory keys = KeyFactory.getInstance(name);
        byte[] all = new byte[size];
        Arrays.fill(all, (byte) -1);
        PrivateKey full = keys.generatePrivate(new XECPrivateKeySpec(new NamedParameterSpec(name), all));
        BigInteger p = name.equals("X25519") ? BigInteger.ONE.shiftLeft(255).subtract(BigInteger.valueOf(19))
                : BigInteger.ONE.shiftLeft(448).subtract(BigInteger.ONE.shiftLeft(224)).subtract(BigInteger.ONE);
        for (BigInteger u : new BigInteger[] {BigInteger.ZERO, BigInteger.ONE, BigInteger.TWO, BigInteger.valueOf(9), p.subtract(BigInteger.ONE), p.subtract(BigInteger.TWO)}) {
            try {
                say(of(agree(name, full, keys.generatePublic(new XECPublicKeySpec(new NamedParameterSpec(name), u)))));
            } catch (Exception e) { say(e.toString()); }
        }
    }

    static void digests() throws Exception {
        Random r = new Random(10);
        byte[] data = new byte[5000];
        r.nextBytes(data);
        for (String name : new String[] {"MD2", "MD5", "SHA-1", "SHA-224", "SHA-256", "SHA-384", "SHA-512", "SHA-512/224", "SHA-512/256", "SHA3-256", "SHA3-512"}) {
            MessageDigest d = MessageDigest.getInstance(name);
            for (int at = 0, step = 1; at < data.length; at += step, step = step * 2 + 1) d.update(data, at, Math.min(step, data.length - at));
            MessageDigest copy = (MessageDigest) d.clone();
            d.update(data, 1, 4096);
            say(name + " " + of(d.digest()) + " " + of(copy.digest(data)) + " " + of(d.digest()));
            for (int n : new int[] {55, 56, 63, 64, 65, 111, 112, 127, 128, 129, 191, 192}) d.update(d.digest(Arrays.copyOfRange(data, 3, 3 + n)));
            say(of(d.digest()));
        }
    }

    public static void main(String[] args) throws Exception {
        digests();
        curve("secp256r1", "SHA256");
        curve("secp384r1", "SHA384");
        curve("secp521r1", "SHA512");
        ladder("X25519", 32);
        ladder("X448", 56);
        throw new RuntimeException("R:" + said);
    }
}
