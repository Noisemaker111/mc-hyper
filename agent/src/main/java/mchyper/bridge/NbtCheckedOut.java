// The sampled form of NbtOut: every write also goes to a real DataOutputStream, and the JDK's bytes are what is written if they differ.
package mchyper.bridge;

import java.io.ByteArrayOutputStream;
import java.io.DataOutputStream;
import java.io.IOException;

final class NbtCheckedOut extends NbtOut {
    final ByteArrayOutputStream bytes = new ByteArrayOutputStream(1 << 16);
    private final DataOutputStream stock = new DataOutputStream(bytes);

    // Each method below writes stock's form from the same argument. Calls NbtOut makes to its own public methods land here too,
    // so a method that delegates (float, double, byte[], chars) is not overridden.
    @Override public void write(int v) throws IOException { super.write(v); stock.write(v); }
    @Override public void writeBoolean(boolean v) throws IOException { super.writeBoolean(v); stock.writeBoolean(v); }
    @Override public void writeByte(int v) throws IOException { super.writeByte(v); stock.writeByte(v); }
    @Override public void writeShort(int v) throws IOException { super.writeShort(v); stock.writeShort(v); }
    @Override public void writeChar(int v) throws IOException { super.writeChar(v); stock.writeChar(v); }
    @Override public void writeInt(int v) throws IOException { super.writeInt(v); stock.writeInt(v); }
    @Override public void writeLong(long v) throws IOException { super.writeLong(v); stock.writeLong(v); }
    @Override public void write(byte[] from, int off, int len) throws IOException { super.write(from, off, len); stock.write(from, off, len); }
    @Override public void writeBytes(String s) throws IOException { super.writeBytes(s); stock.writeBytes(s); }
    @Override public void writeUTF(String s) throws IOException { super.writeUTF(s); stock.writeUTF(s); }
}
