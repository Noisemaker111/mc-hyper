import java.lang.annotation.*;
import java.lang.reflect.Field;

@Retention(RetentionPolicy.RUNTIME)
@interface Limit { int value(); }

@Retention(RetentionPolicy.RUNTIME)
@interface Label { String[] value(); }

class Options {
    @Limit(23) @Label({"one", "two"}) public int count = 11;
    public boolean enabled;
    public double scale;
    public long distance;
    public float precision;
    public byte small = -8;
    public char symbol = 65535;
    public short medium;
    private int hidden = 19;
    public final int fixed;
    Options() { fixed = 17; }
    int hiddenValue() { return hidden; }
}

class Child extends Options {
    public int count = 7;
}

class Registry {
    static int runs;
    static { runs++; }
    private static Options active = new Options();
    // Exercise a real putstatic. ConstantValue preparation belongs to the loader.
    public static final int CONSTANT;
    static { CONSTANT = 41; }
    static Options current() { return active; }
}

record Locked(int count) {}

class ReadConfig {
    static int probe() throws Exception {
        Child c = new Child();
        Field f = Options.class.getDeclaredField("count");
        if (!f.canAccess(c) || f.getInt(c) != 11) return -1;
        f.setByte(c, (byte)-6);
        if (((Options)c).count != -6 || c.count != 7 || f.getLong(c) != -6) return -2;
        f.set(c, Integer.valueOf(31));
        if (((Integer)f.get(c)).intValue() != 31) return -3;
        Field flag = Options.class.getDeclaredField("enabled");
        flag.setBoolean(c, true);
        if (!flag.getBoolean(c) || !c.enabled) return -4;
        Field distance = Options.class.getDeclaredField("distance");
        distance.set(c, Integer.valueOf(-123));
        if (c.distance != -123L || distance.getDouble(c) != -123.0) return -5;
        Field scale = Options.class.getDeclaredField("scale");
        scale.setDouble(c, 6.25);
        if (scale.getDouble(c) != 6.25 || c.scale != 6.25) return -6;
        Field precision = Options.class.getDeclaredField("precision");
        precision.setLong(c, 16777217L);
        if (precision.getFloat(c) != 16777216f || precision.getDouble(c) != 16777216.0) return -7;
        Field small = Options.class.getDeclaredField("small");
        Field medium = Options.class.getDeclaredField("medium");
        Field symbol = Options.class.getDeclaredField("symbol");
        medium.setShort(c, small.getShort(c));
        if (medium.getShort(c) != -8 || small.getByte(c) != -8 || symbol.getInt(c) != 65535) return -8;
        symbol.setChar(c, 'A');
        scale.setFloat(c, 3.5f);
        return symbol.getChar(c) + f.getInt(c) + (int)c.scale;
    }
}

class WriteConfig {
    static int probe() throws Exception {
        Field f = Registry.class.getDeclaredField("active");
        if (f.canAccess(null)) return -1;
        Options c = new Options();
        try { f.set(null, c); return -2; } catch (IllegalAccessException ok) {}
        f.setAccessible(true);
        if (!f.canAccess(null) || f.get(null) == null) return -3;
        f.set("ignored", c);
        if (Registry.current() != c || f.get(null) != c || Registry.runs != 1) return -4;
        Field runs = Registry.class.getDeclaredField("runs");
        if (!runs.canAccess(null) || ((Integer)runs.get(null)).intValue() != 1) return -12;
        try { f.set(null, "invalid"); return -5; } catch (IllegalArgumentException ok) {}
        if (Registry.current() != c) return -6;
        try { f.canAccess(c); return -7; } catch (IllegalArgumentException ok) {}
        f.set(null, null);
        if (Registry.current() != null) return -8;
        Field hidden = Options.class.getDeclaredField("hidden");
        Field fresh = Options.class.getDeclaredField("hidden");
        hidden.setAccessible(true);
        hidden.setInt(c, 59);
        if (fresh.canAccess(c)) return -9;
        try { fresh.setInt(c, 78); return -10; } catch (IllegalAccessException ok) {}
        hidden.setAccessible(false);
        try { hidden.getInt(c); return -11; } catch (IllegalAccessException ok) {}
        return c.hiddenValue();
    }
}

class BadWrites {
    static int probe() throws Exception {
        Options c = new Options();
        Field f = Options.class.getDeclaredField("count");
        try { f.setLong(c, 87L); return -1; } catch (IllegalArgumentException ok) {}
        try { f.set(c, null); return -2; } catch (IllegalArgumentException ok) {}
        try { f.set(c, Long.valueOf(90)); return -3; } catch (IllegalArgumentException ok) {}
        try { f.setBoolean(c, true); return -4; } catch (IllegalArgumentException ok) {}
        try { f.getByte(c); return -5; } catch (IllegalArgumentException ok) {}
        try { f.setInt(null, 88); return -6; } catch (NullPointerException ok) {}
        try { f.getInt("other"); return -7; } catch (IllegalArgumentException ok) {}
        try { f.canAccess(null); return -8; } catch (IllegalArgumentException ok) {}
        try { f.canAccess("other"); return -9; } catch (IllegalArgumentException ok) {}
        Field fixed = Options.class.getDeclaredField("fixed");
        try { fixed.setInt(c, 89); return -10; } catch (IllegalAccessException ok) {}
        if (fixed.getInt(c) != 17) return -11;
        fixed.setAccessible(true);
        fixed.setInt(c, 13);
        Field constant = Registry.class.getDeclaredField("CONSTANT");
        constant.setAccessible(true);
        try { constant.setInt(null, 71); return -12; } catch (IllegalAccessException ok) {}
        Locked locked = new Locked(5);
        Field record = Locked.class.getDeclaredField("count");
        record.setAccessible(true);
        try { record.setInt(locked, 72); return -13; } catch (IllegalAccessException ok) {}
        if (constant.getInt(null) != 41 || locked.count() != 5 || c.fixed != 13) return -14;
        return c.count;
    }
}

class ScanConfig {
    static int probe() throws Exception {
        Field f = Options.class.getDeclaredField("count");
        Annotation[] first = f.getDeclaredAnnotations();
        if (first.length != 2 || first[0] != f.getAnnotation(Limit.class)) return -1;
        first[0] = null;
        Annotation[] copy = f.getAnnotations();
        if (copy.length != 2 || copy[1] != f.getAnnotation(Label.class)) return -2;
        if (Options.class.getDeclaredField("scale").getAnnotations().length != 0) return -3;
        return ((Limit)copy[0]).value();
    }
}

public class FieldProbe {
    public static void main(String[] args) throws Exception {
        System.out.println(ReadConfig.probe());
        System.out.println(WriteConfig.probe());
        System.out.println(BadWrites.probe());
        System.out.println(ScanConfig.probe());
    }
}
