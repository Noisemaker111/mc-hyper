// What a rule ({@code x -> x instanceof Dragon && ..}) can never accept, read from its code as its class loads (patch/FleePatch): anything that is
// not a Dragon. A search that ends in such a rule need not look at the rest.
package mchyper.bridge;

import java.util.*;

public final class Rules {
    private Rules() {}

    private static final class Only {
        final String name;
        final Class<?> by;
        Only(String name, Class<?> by) { this.name = name; this.by = by; }
    }
    /** Rules are lambdas: they equal only themselves. */
    private static final Map<Object, Only> ONLY = Collections.synchronizedMap(new WeakHashMap<Object, Only>());

    /** Called where a rule is made: {@code name} is the class it asks for first, {@code by} the class whose code it is. */
    public static java.util.function.Predicate<?> made(java.util.function.Predicate<?> rule, String name, Class<?> by) {
        ONLY.put(rule, new Only(name, by));
        return rule;
    }

    /** The class everything this rule accepts is of, or null when nothing is known. */
    public static Class<?> only(Object rule) {
        Only o = rule == null ? null : ONLY.get(rule);
        if (o == null) return null;
        try { return Class.forName(o.name, false, o.by.getClassLoader()); } catch (Throwable absent) { return null; }
    }
}
