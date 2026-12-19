import java.lang.reflect.*;
import java.util.*;
import java.util.stream.Collectors;

// Only run explicitly trusted fixtures and isolated bodies. Preserve one
// receiver for the whole sequence so writes can affect later calls.
public final class CompiledCalls {
    static final int[] INPUTS = {7, -13, 31, Integer.MAX_VALUE, -1, 0, Integer.MIN_VALUE};

    public static void main(String[] args) throws Exception {
        for (String name : args) {
            Class<?> type = Class.forName(name);
            Method observer;
            try { observer = type.getDeclaredMethod("snapshot"); }
            catch (NoSuchMethodException absent) { observer = null; }
            Method[] methods = type.getDeclaredMethods();
            Arrays.sort(methods, Comparator.comparing(Method::getName));
            for (Method m : methods) {
                if (!Modifier.isPublic(m.getModifiers()) || m.isSynthetic() || m.equals(observer)) continue;
                boolean instance = !Modifier.isStatic(m.getModifiers());
                Object receiver = instance ? type.getDeclaredConstructor().newInstance() : null;
                Field[] fields = instance ? type.getFields() : new Field[0];
                Arrays.sort(fields, Comparator.comparing(Field::getName));
                for (int i = 0; i < fields.length; i++) fields[i].setInt(receiver, 17 + i);
                String desc = m.getReturnType().descriptorString();
                desc = "(" + "I".repeat(m.getParameterCount()) + ")" + desc;
                for (int step = 0; step < INPUTS.length; step++) {
                    Object[] values = new Object[m.getParameterCount()];
                    for (int j = 0; j < values.length; j++) values[j] = INPUTS[(step + j) % INPUTS.length];
                    String input = Arrays.stream(values).map(Object::toString).collect(Collectors.joining(","));
                    String result;
                    try {
                        Object value = m.invoke(receiver, values);
                        result = value == null ? "void" : value.toString();
                    } catch (InvocationTargetException thrown) {
                        Throwable cause = thrown.getCause();
                        if (!(cause instanceof RuntimeException)) throw thrown;
                        result = "throws:" + cause.getClass().getName().replace('.', '/');
                    }
                    String state = observer == null ? "-" : "trace:" + observer.invoke(null);
                    if (instance) {
                        var parts = new StringJoiner(",");
                        for (Field f : fields) parts.add(f.getName() + "=" + f.getInt(receiver));
                        state = "fields:" + parts;
                    }
                    System.out.println(String.join("\t", name.replace('.', '/'), m.getName(), desc, input, result, state));
                }
            }
        }
    }
}
