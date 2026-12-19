import java.util.ArrayList;
import java.util.List;

// Keep the count across calls so retrying any frame after a throw is observable.
public final class IndexOfFixture {
    static int comparisons;
    public static int snapshot() { return comparisons; }

    static final class Query {
        final int key;
        List<Query> replaceNext;
        Query(int key) { this.key = key; }

        @Override public boolean equals(Object other) {
            comparisons++;
            if (key == 7) throw new IllegalStateException();
            if (replaceNext != null && other != this) replaceNext.set(1, this);
            return other instanceof Query q && key == q.key;
        }
    }

    public static int byEquality(int key) {
        List<Query> values = new ArrayList<>();
        values.add(new Query(-13));
        values.add(null);
        values.add(new Query(31));
        values.add(new Query(31));
        Query query = new Query(key);
        // A snapshot would miss the replacement. An identity shortcut would
        // skip the second comparison, leaving the wrong count.
        if (key == 0) query.replaceNext = values;
        try {
            return values.indexOf(query);
        } catch (IllegalStateException failure) {
            // The handler requires interpreter fallback in the native-first loader.
            throw failure;
        }
    }

    public static int byIdentity(int key) {
        ArrayList<Object> values = new ArrayList<>();
        Runnable token = () -> { throw new IllegalArgumentException(); };
        values.add(new Object());
        values.add(null);
        values.add(token);
        return values.indexOf(key < 0 ? token : key == 0 ? null : new Object());
    }
}
