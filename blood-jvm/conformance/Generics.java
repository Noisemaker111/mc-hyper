import java.lang.reflect.AnnotatedParameterizedType;
import java.lang.reflect.ParameterizedType;
import java.lang.reflect.TypeVariable;
import java.util.HashMap;

/** What a type-token library does: map a class's type variables to arguments and print what it finds. */
public class Generics {
    static class Base<A, B> implements Comparable<Base<A, B>> {
        public int compareTo(Base<A, B> other) { return 0; }
    }

    static class Mid<C> extends Base<C, java.util.List<C>> {
    }

    static class Leaf extends Mid<String> {
    }

    public static void main(String[] args) {
        StringBuilder out = new StringBuilder();
        var superType = (ParameterizedType) Mid.class.getGenericSuperclass();
        var variable = (TypeVariable<?>) superType.getActualTypeArguments()[0];
        var declared = Mid.class.getTypeParameters()[0];
        var map = new HashMap<Object, String>();
        map.put(declared, "found");
        out.append(variable.equals(declared)).append(' ').append(variable.hashCode() == declared.hashCode()).append(' ')
                .append(map.get(variable)).append(' ').append(variable.getGenericDeclaration() == Mid.class).append(' ')
                .append(superType.getRawType() == Base.class).append(' ').append(superType.getTypeName()).append(';');
        var annotated = (AnnotatedParameterizedType) Mid.class.getAnnotatedSuperclass();
        var first = annotated.getAnnotatedActualTypeArguments()[0];
        var second = (AnnotatedParameterizedType) annotated.getAnnotatedActualTypeArguments()[1];
        out.append(map.get(first.getType())).append(' ').append(first.getType().getTypeName()).append(' ')
                .append(second.getAnnotatedActualTypeArguments()[0].getType().equals(declared)).append(' ')
                .append(first).append(' ').append(second).append(' ').append(annotated).append(';');
        for (var i : Base.class.getAnnotatedInterfaces()) out.append(i).append(' ');
        out.append(Leaf.class.getAnnotatedSuperclass()).append(' ').append(Object.class.getAnnotatedSuperclass()).append(Runnable.class.getAnnotatedSuperclass()).append(int[].class.getAnnotatedSuperclass());
        // ByteBuddy walks these: an interface has no superclass, an array's is Object.
        for (Class<?> c : new Class<?>[] { Runnable.class, int[].class, String[].class, Object.class })
            out.append(' ').append(c.getSuperclass()).append('/').append(c.getGenericSuperclass());
        throw new RuntimeException("R:" + out);
    }
}
