// What NeoForge's patched event bus calls: once an event has been posted often, one generated method (patch/EventRun) calls its handlers directly instead of one by one through three objects each.
package mchyper.bridge;

import java.lang.invoke.MethodHandles;
import mchyper.agent.Log;

public final class Events {
    private Events() {}

    public static final String ID = "event-dispatch";
    private static final Shadow SHADOW = Shadow.of(ID);
    /** Posts of one event, with the same handlers, before its method is made; and how often one event may get a new one, its handlers having changed. */
    private static final int OFTEN = 2000, AGAIN = 4;

    /** Calls every handler of one list in order. Each generated class is one. */
    public abstract static class Run {
        public abstract void run(Object bus, Object event, Object[] handlers);
    }

    /** Makes the class for a list of handlers; set by patch/EventPatch. */
    public interface Maker { Run make(MethodHandles.Lookup bus, Object[] handlers) throws Throwable; }

    public static volatile Maker maker;
    private static volatile MethodHandles.Lookup bus;

    /** What is known of one class of event. A race loses a count or makes a method twice, nothing else. */
    private static final class Slot {
        int posts, made;
        volatile Made now;
    }

    private static final class Made {
        final Object[] handlers;
        final Run run;
        Made(Object[] handlers, Run run) { this.handlers = handlers; this.run = run; }
    }

    private static final ClassValue<Slot> SLOTS = new ClassValue<Slot>() { @Override protected Slot computeValue(Class<?> c) { return new Slot(); } };

    /** Run by the patched bus's class initialiser. */
    public static void start(MethodHandles.Lookup in) { bus = in; }

    /** The method for this event's handlers, or null: then the bus goes through them itself. The bus makes a new array whenever a handler comes or goes. */
    public static Run of(Object event, Object[] handlers) {
        Slot s = SLOTS.get(event.getClass());
        Made m = s.now;
        if (m == null || m.handlers != handlers) {
            // another list: the handlers changed, or another bus posts the same event
            if (s.made > AGAIN || handlers.length < 2) return null;
            s.now = new Made(handlers, null);
            s.posts = 0;
            return null;
        }
        if (m.run != null) { SHADOW.count(); return m.run; }
        if (s.made > AGAIN || ++s.posts != OFTEN) return null;
        s.made++;
        try {
            Run r = maker.make(bus, handlers);
            s.now = new Made(handlers, r);
            Log.info("events: " + event.getClass().getName() + " calls its " + handlers.length + " handlers directly");
            return r;
        } catch (Throwable t) {
            s.made = AGAIN + 1;
            Log.info("events: " + event.getClass().getName() + " stays stock: " + t);
            return null;
        }
    }

    /** The bus's own way to the handlers of a class of event; null where it is another bus than the one this was read from. */
    private static final class Lists {
        static final java.lang.invoke.MethodHandle LIST, HANDLERS;
        static {
            java.lang.invoke.MethodHandle list = null, handlers = null;
            try {
                MethodHandles.Lookup in = bus;
                Class<?> of = Class.forName("net.neoforged.bus.ListenerList", false, in.lookupClass().getClassLoader());
                list = in.findVirtual(in.lookupClass(), "getListenerList", java.lang.invoke.MethodType.methodType(of, Class.class)).asType(java.lang.invoke.MethodType.methodType(Object.class, Object.class, Class.class));
                java.lang.reflect.Method m = of.getMethod("getListeners");
                handlers = in.unreflect(m).asType(java.lang.invoke.MethodType.methodType(Object[].class, Object.class));
            } catch (Throwable t) {
                Log.info("events: who listens is not known: " + t);
                list = null;
            }
            LIST = list;
            HANDLERS = handlers;
        }
    }

    /** Whether posting this event would call nobody. False too when that is not known. */
    public static boolean unheard(Object on, Class<?> event) {
        if (bus == null || on.getClass() != bus.lookupClass() || Lists.LIST == null) return false;
        try { return ((Object[]) Lists.HANDLERS.invokeExact((Object) Lists.LIST.invokeExact(on, event))).length == 0; } catch (Throwable t) { return false; }
    }

    private static final ThreadLocal<Object[]> CONSTANTS = new ThreadLocal<Object[]>();

    /** The objects a generated class keeps as constants, for its initialiser. */
    public static Object[] constants() { return CONSTANTS.get(); }

    public static void constants(Object[] c) { if (c == null) CONSTANTS.remove(); else CONSTANTS.set(c); }
}
