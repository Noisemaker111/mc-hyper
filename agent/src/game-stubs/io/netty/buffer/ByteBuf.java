// Compile-time shape of the game's or Netty's class; never packed.
package io.netty.buffer;

public abstract class ByteBuf {
    public abstract int readerIndex();
    public abstract ByteBuf readerIndex(int i);
    public abstract int writerIndex();
    public abstract ByteBuf writerIndex(int i);
    public abstract int capacity();
    public abstract ByteBuf clear();
    public abstract boolean hasMemoryAddress();
    public abstract long memoryAddress();
    public abstract java.nio.ByteBuffer nioBuffer(int at, int n);
    public abstract int nioBufferCount();
    public abstract ByteBuf ensureWritable(int n);
    public abstract java.nio.ByteOrder order();
    public abstract long getLong(int at);
    public abstract boolean release();
}
