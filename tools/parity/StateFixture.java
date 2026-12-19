import java.util.ArrayList;
import java.util.List;

// Independent receiver, lambda, library and exception paths over mutable state.
public final class StateFixture {
    static final class Cell {
        int value;
        Cell(int value) { this.value = value; }
        void add(int delta) { value += delta; }
    }
    interface Step { int run(int input); }
    static int trace;
    public static int snapshot() { return trace; }
    static int divide(int x) { trace += 5; return Integer.MIN_VALUE / x; }

    public static int callback(int x) {
        Cell cell = new Cell(x);
        Step cb = v -> { cell.add(v); return divide(v); };
        trace = 17;
        try {
            return cb.run(x);
        } catch (IllegalArgumentException wrong) {
            return -11;
        } catch (ArithmeticException expected) {
            trace += 29;
            return cell.value;
        } finally {
            trace += cell.value + 1;
        }
    }

    public static int collection(int x) {
        List<Cell> cells = new ArrayList<>();
        Cell shared = new Cell(7);
        cells.add(shared);
        cells.add(shared);
        cells.add(new Cell(3));
        trace = 1;
        cells.forEach(c -> { c.add(x); trace = 31 * trace + c.value; });
        return cells.get(0).value + cells.get(2).value;
    }

    public static int interrupted(int x) {
        List<Cell> cells = new ArrayList<>();
        cells.add(new Cell(2));
        cells.add(new Cell(3));
        cells.add(new Cell(5));
        trace = 11;
        RuntimeException marker = new IllegalStateException();
        try {
            cells.forEach(c -> {
                trace = 31 * trace + c.value;
                if (c.value == 3) throw marker;
                c.add(x);
            });
            return -17;
        } catch (RuntimeException caught) {
            return caught == marker ? cells.get(0).value + cells.get(2).value : -19;
        }
    }

    public static int escape(int x) {
        trace = x + 2;
        return divide(x);
    }

    public static int afterThrow(int x) {
        trace = 13;
        int result = divide(x);
        trace = 37;
        return result;
    }

    public static int remainder(int x) {
        trace = x - 2;
        return Integer.MIN_VALUE % x;
    }

    public static int wide(int x) {
        trace = x;
        try {
            long v = Long.MIN_VALUE / (long)x;
            trace += (int)(v >>> 32);
            return (int)(v ^ (Long.MIN_VALUE % (long)x));
        } catch (RuntimeException expected) {
            trace++;
            return 41;
        }
    }

    public static int iterator(int x) {
        List<Cell> list = new ArrayList<>();
        list.add(new Cell(x));
        var it = list.iterator();
        trace = it.next().value;
        try { return it.next().value; }
        catch (java.util.NoSuchElementException expected) {
            return it.hasNext() ? -5 : trace + 3;
        }
    }

    public static int bounds(int x) {
        List<Cell> list = new ArrayList<>();
        list.add(new Cell(11));
        trace = x;
        try {
            int old = list.set(x, new Cell(27)).value;
            return old + list.get(x).value;
        } catch (IndexOutOfBoundsException expected) {
            trace = list.get(0).value;
            return list.get(x).value;
        }
    }

    public static int optional(int x) {
        RuntimeException marker = new IllegalStateException();
        java.util.Optional<Cell> value = java.util.Optional.ofNullable(x == 0 ? null : new Cell(x));
        trace = 23;
        try {
            return value.orElseThrow(() -> { trace++; return marker; }).value;
        } catch (IllegalStateException expected) { return expected == marker ? 17 : -17; }
    }

    public static int required(int x) {
        trace = 1;
        try { return java.util.Objects.requireNonNull(x == 0 ? null : new Cell(x)).value; }
        catch (NullPointerException expected) { trace = 43; return -47; }
    }

    public static int floor(int x) {
        trace = x;
        int quotient = Math.floorDiv(Integer.MIN_VALUE, x);
        trace = Math.floorMod(31, x);
        return quotient;
    }

    static final class Stop extends RuntimeException {
        int code;
        Stop(int code) { this.code = code; }
    }

    static void rethrow(Stop signal) {
        try { throw signal; }
        catch (RuntimeException original) { trace++; throw original; }
        finally { trace += 7; }
    }

    public static int nested(int x) {
        Stop signal = new Stop(x);
        trace = 13;
        try {
            rethrow(signal);
            return -11;
        } catch (IllegalArgumentException wrong) {
            return -13;
        } catch (Exception caught) {
            return caught == signal && caught instanceof RuntimeException ? ((Stop)caught).code : -17;
        }
    }

    static final class Provider {
        static int apply(int x) { return 3 * x + 1; }
    }

    public static int missing(int x) {
        trace = x;
        try { return Provider.apply(x); }
        catch (Throwable bad) { return -1; }
    }
}
