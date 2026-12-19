import java.lang.reflect.*;
import java.util.*;

// Only run explicitly trusted, isolated test classes with this probe.
public final class CompiledCalls {
    public static void main(String[] args) throws Exception {
        for (String name : args) {
            Class<?> type = Class.forName(name);
            Method[] methods = type.getDeclaredMethods();
            Arrays.sort(methods, Comparator.comparing(Method::getName));
            for (Method m : methods) {
                int flags = m.getModifiers();
                if (!Modifier.isPublic(flags) || !Modifier.isStatic(flags) || m.isSynthetic()
                        || m.getReturnType() != int.class || !Arrays.equals(m.getParameterTypes(), new Class<?>[]{int.class})) continue;
                for (int x : new int[]{7, -13, 31, Integer.MAX_VALUE}) {
                    System.out.println(name.replace('.', '/') + "\t" + m.getName() + "\t" + x + "\t" + m.invoke(null, x));
                }
            }
        }
    }
}
