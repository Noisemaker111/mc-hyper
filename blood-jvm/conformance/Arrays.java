import java.lang.reflect.Array;
import java.lang.reflect.ParameterizedType;
import java.lang.reflect.WildcardType;
import java.util.ArrayList;
import java.util.List;

/** A reference array keeps the class it was made with through casts, copies and reflection. */
public class Arrays {
    static final StringBuilder OUT = new StringBuilder();
    static void note(Object o) { OUT.append(o).append(' '); }
    enum Color { RED, GREEN }
    static class Wild extends java.util.HashMap<List<? extends Number>, List<? super Integer>> {}

    static void kinds(Object o) {
        note(o.getClass().getName() + ":" + (o instanceof Object[]) + (o instanceof String[]) + (o instanceof CharSequence[])
            + (o instanceof Number[]) + (o instanceof Runnable[]) + (o instanceof Object[][]) + (o instanceof int[][]));
    }

    public static void main(String[] args) throws Exception {
        kinds(new String[1]);
        kinds(new Integer[0]);
        kinds(new Object[0]);
        kinds(new String[1][2]);
        kinds(new int[1][2]);
        kinds(new ArrayList<String[]>(List.of()).toArray(new String[0][]));
        kinds(Array.newInstance(Integer.class, 1));
        kinds(args.clone());
        kinds(java.util.Arrays.copyOf(new Integer[] {1}, 3));
        kinds(List.of("a").toArray(new String[0]));
        kinds(List.of("a").stream().toArray(String[]::new));
        kinds(Color.values());
        kinds(Color.class.getEnumConstants());
        kinds(String.class.getInterfaces());
        kinds("a,b".split(","));
        Object objects = new Object[0];
        try {
            note(((String[]) objects).length);
        } catch (ClassCastException e) {
            note("cast refused");
        }
        var type = (ParameterizedType) Wild.class.getGenericSuperclass();
        for (var arg : type.getActualTypeArguments()) {
            var w = (WildcardType) ((ParameterizedType) arg).getActualTypeArguments()[0];
            note(w.getUpperBounds()[0]);
            note(w.getUpperBounds()[0]);
            note(w.getLowerBounds().length);
        }
        note(type.hashCode() == type.hashCode());
        throw new RuntimeException("R:" + OUT);
    }
}
