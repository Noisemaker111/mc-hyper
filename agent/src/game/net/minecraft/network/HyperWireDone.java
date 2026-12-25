// Tells every packet of a batch what became of it, in order, when the batch's one write is done.
package net.minecraft.network;

import io.netty.channel.*;
import io.netty.util.concurrent.GenericFutureListener;

final class HyperWireDone implements GenericFutureListener<ChannelFuture> {
    /** One promise, several, or null. */
    private final Object promises;

    HyperWireDone(Object promises) { this.promises = promises; }

    @Override public void operationComplete(ChannelFuture f) {
        if (promises == null) return;
        if (promises instanceof ChannelPromise[]) for (ChannelPromise p : (ChannelPromise[]) promises) tell(p, f);
        else tell((ChannelPromise) promises, f);
    }

    private static void tell(ChannelPromise p, ChannelFuture f) { if (f.isSuccess()) p.trySuccess(); else p.tryFailure(f.cause()); }
}
