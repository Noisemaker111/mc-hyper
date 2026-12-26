// Rules as mods write them: those that accept one class only, and those that only look like it.
package mchyper.test.fixture;

import java.util.function.Predicate;

public class Rule {
    public static Predicate<Object> plain() { return x -> x instanceof Vec; }
    public static Predicate<Object> also(long far, boolean on) { return x -> x instanceof Vec && on && far > 1; }
    public static Predicate<Object> not() { return x -> !(x instanceof Vec); }
    public static Predicate<Object> or(boolean on) { return x -> x instanceof Vec || on; }
    public static Predicate<Object> other(Object held) { return x -> held instanceof Vec && x != null; }
    public static Predicate<Object> later(boolean on) { return x -> on && x instanceof Vec; }
    public static Predicate<Object> either() { return x -> x instanceof Vec ? x.hashCode() != 0 : x instanceof Box; }
}
