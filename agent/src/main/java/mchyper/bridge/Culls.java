// Which entities cannot be on screen: the switch of the family; the work is in src/game/.../HyperCull and blood-dropin/visible.blood.
package mchyper.bridge;

public final class Culls {
    private Culls() {}

    public static final Around.Part PART = new Around.Part("client-frame.entity-visibility");
}
