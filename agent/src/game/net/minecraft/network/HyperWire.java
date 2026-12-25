// One player's outgoing packets, batched: each is encoded once into a shared buffer, and at the flush Blood frames and compresses all of
// them in one call and the socket gets one write. Defined beside the game's own network classes by bridge/Wire.
package net.minecraft.network;

import io.netty.buffer.ByteBuf;
import io.netty.channel.*;
import java.nio.*;
import java.util.*;
import mchyper.bridge.Wire;
import net.minecraft.network.protocol.*;

/**
 * Stands in for the handlers between the bundle unpacker and the length prepender while they are exactly the game's own. Anything
 * unusual (another handler in between, a packet that ends the protocol, one large enough for the splitter, an encoder that throws)
 * takes back what it wrote, sends what is waiting, and lets the game's own path handle that packet. Runs on the channel's event loop.
 */
public final class HyperWire {
    private static final int DRAIN = 1 << 16, KEEP = 1 << 18, PACKETS = 1024, LARGE = 2000000;

    private ChannelHandlerContext encoderAt, prependerAt;
    private PacketEncoder encoder;
    private CompressionEncoder compressor;
    private ByteBuf raw;
    private final ByteBuffer lens = ByteBuffer.allocateDirect(PACKETS * 4).order(ByteOrder.nativeOrder());
    private final long lensAt = Wire.address(lens);
    private int packets, promised;
    private ChannelPromise[] promises = new ChannelPromise[64];
    private final ArrayList<Object> parts = new ArrayList<Object>();

    /** Whether the packet was taken; false leaves it to the game's own path, with everything before it already on its way. */
    static boolean write(PacketBundleUnpacker at, ChannelHandlerContext ctx, Object msg, ChannelPromise promise) {
        HyperWire w = (HyperWire) at.mchyper$wire;
        if (w == null) {
            if (!Wire.on()) return false;
            at.mchyper$wire = w = new HyperWire();
        }
        return w.take(at, ctx, msg, promise);
    }

    private boolean take(PacketBundleUnpacker at, ChannelHandlerContext ctx, Object msg, ChannelPromise promise) {
        if (!(msg instanceof Packet) || ((Packet<?>) msg).isTerminal() || !Wire.on() || packets == 0 && !chain(at, ctx)) { drain(); return false; }
        int mark = raw.writerIndex(), before = packets;
        try {
            if (msg instanceof BundlePacket) {
                parts.clear();
                at.encode(ctx, (Packet<?>) msg, parts);
                if (parts.isEmpty() || packets + parts.size() > PACKETS) throw REFUSED;
                for (int i = 0; i < parts.size(); i++) encode((Packet<?>) parts.get(i));
                parts.clear();
            } else encode((Packet<?>) msg);
        } catch (Throwable t) { // the game's own path meets the same packet next, and fails the way it always does
            parts.clear();
            packets = before;
            raw.readerIndex(0).writerIndex(mark);
            drain();
            Wire.left();
            return false;
        }
        if (!promise.isVoid()) {
            if (promised == promises.length) promises = Arrays.copyOf(promises, promised * 2);
            promises[promised++] = promise;
        }
        if (raw.writerIndex() >= DRAIN || packets == PACKETS) drain();
        return true;
    }

    private static final RuntimeException REFUSED = Wire.quiet("left to the game");

    private void encode(Packet<?> p) throws Exception {
        if (p.isTerminal()) throw REFUSED;
        int start = raw.writerIndex();
        raw.readerIndex(start); // the encoder reports readableBytes as this packet's size
        encoder.encode(encoderAt, p, raw);
        int n = raw.writerIndex() - start;
        if (n <= 0 || n > LARGE || raw.readerIndex() != start) throw REFUSED;
        if (Wire.unsure(p.getClass()) && !alone(p, start, n)) throw REFUSED;
        lens.putInt(packets++ * 4, n);
    }

    /** The first packets of a class are also encoded into a buffer of their own, as the game does: an encoder that depends on where it writes would differ. */
    private boolean alone(Packet<?> p, int start, int n) {
        ByteBuf a = encoderAt.alloc().directBuffer(n), b = null;
        try {
            encoder.getProtocolInfo().codec().encode(a, p);
            ByteBuffer ours = raw.nioBuffer(start, n);
            if (ours.equals(a.nioBuffer(0, a.writerIndex()))) return Wire.same(p.getClass(), true);
            b = encoderAt.alloc().directBuffer(n); // some packets read live data, or an unordered set: two of the game's own encodings differ too
            encoder.getProtocolInfo().codec().encode(b, p);
            return Wire.same(p.getClass(), !a.nioBuffer(0, a.writerIndex()).equals(b.nioBuffer(0, b.writerIndex())));
        } finally {
            a.release();
            if (b != null) b.release();
        }
    }

    /** Whether the handlers from here to the length prepender are the game's own and nothing else. Asked for every batch. */
    private boolean chain(PacketBundleUnpacker at, ChannelHandlerContext ctx) {
        ChannelHandler prepender = null, compress = null, encode = null;
        boolean here = false;
        for (Map.Entry<String, ChannelHandler> e : ctx.pipeline()) {
            ChannelHandler h = e.getValue();
            if (h == at) { here = true; break; }
            if (h.getClass() == Varint21LengthFieldPrepender.class) { prepender = h; compress = encode = null; continue; }
            if (prepender == null || !(h instanceof ChannelOutboundHandler)) continue;
            if (h.getClass() == CompressionEncoder.class && compress == null && encode == null) compress = h;
            else if (h.getClass() == PacketEncoder.class && compress != null && encode == null) encode = h;
            else if (encode == null || !Wire.splitter(h.getClass())) return Wire.refuse(ctx, "another handler between the game's own: " + h.getClass().getName());
        }
        if (!here || encode == null) return false; // before login ends there is no compression yet
        if (encode != encoder || compress != compressor || encoderAt == null) {
            encoder = (PacketEncoder) encode;
            compressor = (CompressionEncoder) compress;
            encoderAt = ctx.pipeline().context(encode);
        }
        prependerAt = ctx.pipeline().context(prepender);
        if (compressor.getThreshold() < 0) return false;
        if (raw == null) {
            raw = ctx.alloc().directBuffer(8192);
            if (!raw.hasMemoryAddress()) { raw.release(); raw = null; return Wire.refuse(ctx, "buffers without an address"); }
        }
        return true;
    }

    static void drain(PacketBundleUnpacker at) { if (at.mchyper$wire != null) ((HyperWire) at.mchyper$wire).drain(); }

    static void removed(PacketBundleUnpacker at) {
        HyperWire w = (HyperWire) at.mchyper$wire;
        if (w == null) return;
        w.drain();
        if (w.raw != null) { w.raw.release(); w.raw = null; }
        at.mchyper$wire = null;
    }

    private void drain() {
        if (packets == 0) return;
        int n = packets, size = raw.writerIndex(), threshold = compressor.getThreshold();
        packets = 0;
        raw.readerIndex(0);
        long room = Wire.room(size, lens, n, threshold);
        ByteBuf out = prependerAt.alloc().directBuffer((int) Math.min(Integer.MAX_VALUE - 64, room));
        boolean ok = false;
        try {
            int wrote = out.hasMemoryAddress() ? Wire.frames(raw.memoryAddress(), size, lensAt, n, threshold, out.memoryAddress(), out.capacity()) : 0;
            ok = wrote > 0 && Wire.check(raw.nioBuffer(0, size), lens, n, threshold, out.nioBuffer(0, wrote));
            if (ok) out.writerIndex(wrote);
        } finally { if (!ok) out.release(); }
        Object after = promised == 0 ? null : promised == 1 ? promises[0] : Arrays.copyOf(promises, promised);
        Arrays.fill(promises, 0, promised, null);
        promised = 0;
        ChannelPromise all = prependerAt.newPromise();
        all.addListener(new HyperWireDone(after));
        if (ok) prependerAt.write(out, all);
        else { // Blood did not answer: the game's own compressor and prepender send the same bytes
            for (int i = 0, from = 0; i < n; i++) {
                int len = lens.getInt(i * 4);
                ByteBuf one = encoderAt.alloc().directBuffer(len);
                ByteBuffer to = one.nioBuffer(0, len);
                to.put(raw.nioBuffer(from, len));
                one.writerIndex(len);
                from += len;
                encoderAt.write(one, i == n - 1 ? all : encoderAt.newPromise());
            }
        }
        raw.clear();
        if (raw.capacity() > KEEP) { raw.release(); raw = encoderAt.alloc().directBuffer(8192); }
    }

}
