// Start-up self-check: the compression and NBT paths make their first, compared calls on a spare thread while the game boots, so neither
// loading their classes nor comparing with stock lands in the first minutes of play.
package mchyper.bridge;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInput;
import java.io.DataInputStream;
import java.io.DataOutput;
import java.io.DataOutputStream;
import java.nio.ByteBuffer;
import java.util.zip.Deflater;
import java.util.zip.Inflater;
import mchyper.agent.Log;

public final class Warm implements Runnable {
    private static final int ROUNDS = 48;

    public static void start() {
        Thread t = new Thread(new Warm(), "mc-hyper self-check");
        t.setDaemon(true);
        t.setPriority(Thread.MIN_PRIORITY);
        t.start();
    }

    @Override public void run() {
        long t0 = System.nanoTime();
        try {
            for (int i = 0; i < ROUNDS; i++) round(i);
            Log.info("start-up self-check: " + ROUNDS + " rounds of packets and saved data in " + (System.nanoTime() - t0) / 1000000 + " ms");
        } catch (Throwable t) {
            Log.say("start-up self-check failed: " + t);
        }
    }

    private static void round(int seed) throws Exception {
        // something like a saved chunk: names, small numbers and long arrays
        ByteArrayOutputStream saved = new ByteArrayOutputStream();
        DataOutputStream real = new DataOutputStream(saved);
        DataOutput out = NbtStreams.out(real);
        try {
            for (int i = 0; i < 600; i++) {
                out.writeByte(i & 7);
                out.writeUTF("minecraft:block_" + (i * 31 + seed) % 97);
                out.writeInt(i % 13);
                for (int k = 0; k < 6; k++) out.writeLong((long) (i * 7 + seed) * 0x0101010101L >>> k);
            }
        } finally {
            NbtStreams.outDone(real, out);
        }
        byte[] data = saved.toByteArray(), packed = new byte[data.length + 1024], back = new byte[data.length];

        Deflater d = new HyperDeflater();
        d.setInput(data, 0, data.length);
        d.finish();
        int n = 0;
        while (!d.finished()) n += d.deflate(packed, n, packed.length - n);
        d.end();

        Inflater f = new HyperInflater();
        f.setInput(packed, 0, n);
        same(data, back, f.inflate(back, 0, back.length));
        f.end();

        DataInputStream in = new DataInputStream(new HyperInflaterInputStream(new ByteArrayInputStream(packed, 0, n)));
        DataInput used = NbtStreams.in(in);
        for (int i = 0; i < 600; i++) {
            if (used.readByte() != (i & 7) || !used.readUTF().equals("minecraft:block_" + (i * 31 + seed) % 97) || used.readInt() != i % 13) throw new IllegalStateException("saved data read back differently");
            for (int k = 0; k < 6; k++) if (used.readLong() != (long) (i * 7 + seed) * 0x0101010101L >>> k) throw new IllegalStateException("saved data read back differently");
        }
        NbtStreams.inDone(in, used);
        in.close();

        // packets pass through buffers outside the heap
        ByteBuffer from = ByteBuffer.allocateDirect(n), to = ByteBuffer.allocateDirect(data.length);
        from.put(packed, 0, n).flip();
        HyperInflater direct = new HyperInflater();
        direct.setInput(from);
        int got = direct.inflate(to);
        to.flip();
        to.get(back);
        same(data, back, got);
        direct.end();
    }

    private static void same(byte[] want, byte[] got, int n) {
        if (n != want.length || !java.util.Arrays.equals(want, got)) throw new IllegalStateException("inflated to different bytes");
    }
}
