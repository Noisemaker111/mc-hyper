// Compile-only stand-in for the game's model part class; the agent remaps it to the class it found by structure (never by name).
package hyperclient.stub;

public final class ModelPart {
    /** Injected by the agent: the part's compiled geometry (Object[]), or Bridge.STOCK when the part must stay on the stock path. */
    public Object hyper$c;
}
