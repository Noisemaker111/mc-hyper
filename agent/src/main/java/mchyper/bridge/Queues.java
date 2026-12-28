// Whether scheduled ticks wait in queues of ours (patch/QueuePatch, src/game/.../HyperQueue and HyperTickSet).
package mchyper.bridge;

public final class Queues {
    private Queues() {}

    public static final Around.Part PART = new Around.Part("block-tick.scheduled-queue");
}
