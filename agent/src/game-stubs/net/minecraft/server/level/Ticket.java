// Compile-time shape of the game's class; never packed.
package net.minecraft.server.level;

public final class Ticket<T> {
    public TicketType<T> getType() { return null; }
    protected boolean timedOut(long now) { return false; }
}
