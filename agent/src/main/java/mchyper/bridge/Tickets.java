// Tickets that keep chunks loaded for a while (patch/TicketPatch, src/game/.../HyperTickets): only those with an end are looked at each tick.
package mchyper.bridge;

public final class Tickets {
    private Tickets() {}

    public static final Around.Part PART = new Around.Part("chunk-tick.ticket-expiry");
}
