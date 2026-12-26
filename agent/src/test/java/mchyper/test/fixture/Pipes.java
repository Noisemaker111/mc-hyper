package mchyper.test.fixture;

import java.util.*;
import java.util.stream.*;

/** Streams as the game and mods write them. {@code all} says what each gives; the first five may answer an empty list at once, the rest may not. */
public class Pipes {
    private final int least;
    public Pipes(int least) { this.least = least; }

    public String all(List<Integer> l) {
        StringBuilder b = new StringBuilder();
        b.append(l.stream().filter(x -> x > least).map(x -> x * 2).collect(Collectors.toList())).append(' ');
        b.append(l.stream().anyMatch(x -> x == least)).append(l.stream().noneMatch(x -> x > 1)).append(l.stream().map(String::valueOf).findFirst()).append(' ');
        b.append(l.stream().flatMap(x -> Stream.of(x, x)).count()).append(' ');
        b.append(l.stream().mapToInt(x -> x).sum()).append(' ');
        b.append(later(l)).append(' ');
        Stream<Integer> kept = l.stream();
        b.append(kept.filter(x -> x > 0).count()).append(' ');
        b.append(l.stream().filter(x -> x > 0).limit(2).count());
        return b.toString();
    }

    /** The list is filled between making the stream and finishing it, which the JDK allows: the stream sees what was added. */
    private static long later(List<Integer> l) {
        if (!l.isEmpty()) return -1;
        return l.stream().filter(fill(l)).count();
    }

    private static java.util.function.Predicate<Integer> fill(List<Integer> l) {
        try { l.add(5); return x -> true; } catch (UnsupportedOperationException fixed) { return x -> false; }
    }
}
