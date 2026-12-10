// Fixture for ZipSwap: constructs Deflater/Inflater with several constructors, including inside a conditional (stack map frames).
package mchyper.test.fixture;

import java.util.zip.*;

public class Codec {
    private final Deflater deflater;
    private final Inflater inflater = new Inflater();

    public Codec() { deflater = System.nanoTime() > 0 ? new Deflater(6) : new Deflater(); }

    public Deflater deflater() { return deflater; }

    public Inflater inflater() { return inflater; }

    public byte[] roundTrip(byte[] in) throws DataFormatException {
        deflater.setInput(in);
        deflater.finish();
        byte[] z = new byte[in.length + 1024];
        int n = 0;
        while (!deflater.finished()) n += deflater.deflate(z, n, z.length - n);
        deflater.reset();
        inflater.setInput(z, 0, n);
        byte[] out = new byte[in.length];
        int m = inflater.inflate(out);
        inflater.reset();
        return m == in.length ? out : null;
    }
}
