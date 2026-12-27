// Whether a packet's list of long numbers is copied whole instead of one by one (patch/LongsPatch, src/game/.../HyperLongs).
package mchyper.bridge;

public final class Longs {
    private Longs() {}

    public static final Around.Part PART = new Around.Part("net-protocol.long-arrays");
}
