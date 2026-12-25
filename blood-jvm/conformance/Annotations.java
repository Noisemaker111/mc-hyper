import java.lang.annotation.*;
import java.lang.reflect.*;
import java.util.List;

/** Runtime annotations (JVMS §4.7.16-22) as reflection shows them. */
public class Annotations {
    enum Color { RED, BLUE }
    @Retention(RetentionPolicy.RUNTIME) @interface Nested { String value(); }
    @Retention(RetentionPolicy.RUNTIME) @interface Every {
        byte b() default 1; char c() default 'c'; short s() default 2; int i() default 3; long j() default 4L;
        float f() default 1.5f; double d() default 2.5; boolean z() default true; String str() default "d";
        Class<?> type() default Object.class; Color color() default Color.RED;
        Nested nested() default @Nested("n"); int[] ints() default {1, 2}; String[] strs() default {};
        Color[] colors() default {Color.BLUE};
    }
    @Retention(RetentionPolicy.RUNTIME) @Inherited @interface Passed { String value(); }
    @Retention(RetentionPolicy.RUNTIME) @interface Kept { int value(); }
    @interface Invisible {}
    @Retention(RetentionPolicy.RUNTIME) @Repeatable(Tags.class) @interface Tag { String value(); }
    @Retention(RetentionPolicy.RUNTIME) @interface Tags { Tag[] value(); }
    @Retention(RetentionPolicy.RUNTIME) @Target(ElementType.TYPE_USE) @interface Use { String value(); }

    @Passed("base") @Kept(1) @Invisible static class Base {}
    static class Child extends Base {}

    @Every(b = 7, c = 'x', s = 8, i = 9, j = 10, f = 3.5f, d = 4.5, z = false, str = "s", type = String.class,
            color = Color.BLUE, nested = @Nested("m"), ints = {5}, strs = {"a", "b"}, colors = {Color.RED, Color.BLUE})
    static class Set {}
    @Every static class Defaults {}
    @Tag("a") @Tag("b") static class Tagged {}

    static class Members {
        @Kept(2) public int field;
        @Kept(3) public Members(@Kept(4) int a) {}
        @Kept(5) public void method(@Kept(6) String a, int b, @Kept(7) long c) throws InterruptedException {}
        public @Use("ret") String typed(@Use("param") int a) throws @Use("thrown") Exception { return ""; }
        public List<@Use("elem") String> list;
    }

    static StringBuilder out = new StringBuilder("R:");

    static void add(Object o) { out.append(o).append('|'); }

    static void every(Every e) {
        add(e.b()); add(e.c()); add(e.s()); add(e.i()); add(e.j()); add(e.f()); add(e.d()); add(e.z()); add(e.str());
        add(e.type().getName()); add(e.color()); add(e.nested().value()); add(java.util.Arrays.toString(e.ints()));
        add(java.util.Arrays.toString(e.strs())); add(java.util.Arrays.toString(e.colors()));
        add(e.annotationType().getSimpleName());
    }

    public static void main(String[] args) throws Exception {
        every(Set.class.getAnnotation(Every.class));
        every(Defaults.class.getAnnotation(Every.class));
        add(Set.class.getAnnotation(Every.class).equals(Set.class.getAnnotation(Every.class)));
        add(Set.class.getAnnotation(Every.class).equals(Defaults.class.getAnnotation(Every.class)));

        add(Base.class.getAnnotation(Passed.class).value()); add(Base.class.getAnnotation(Kept.class).value());
        add(Base.class.getAnnotation(Invisible.class)); add(Base.class.getAnnotations().length);
        add(Child.class.getAnnotation(Passed.class).value()); add(Child.class.getAnnotation(Kept.class));
        add(Child.class.getDeclaredAnnotation(Passed.class)); add(Child.class.getAnnotations().length);
        add(Child.class.getDeclaredAnnotations().length); add(Child.class.isAnnotationPresent(Passed.class));
        add(Child.class.getAnnotationsByType(Passed.class).length);
        add(Child.class.getDeclaredAnnotationsByType(Passed.class).length);
        add(Object.class.getAnnotations().length); add(int.class.getAnnotation(Kept.class));
        add(int[].class.getAnnotations().length);

        add(Tagged.class.getAnnotation(Tag.class)); add(Tagged.class.getAnnotationsByType(Tag.class).length);
        add(Tagged.class.getAnnotationsByType(Tag.class)[1].value());
        add(Tagged.class.getDeclaredAnnotationsByType(Tag.class)[0].value());

        Field field = Members.class.getDeclaredField("field");
        add(field.getAnnotation(Kept.class).value()); add(field.getDeclaredAnnotations().length);
        add(field.isAnnotationPresent(Passed.class));
        Constructor<?> ctor = Members.class.getDeclaredConstructor(int.class);
        add(ctor.getAnnotation(Kept.class).value());
        add(((Kept) ctor.getParameterAnnotations()[0][0]).value());
        Method method = Members.class.getDeclaredMethod("method", String.class, int.class, long.class);
        add(method.getAnnotation(Kept.class).value()); add(method.getAnnotationsByType(Kept.class).length);
        for (Annotation[] row : method.getParameterAnnotations()) {
            add(row.length == 0 ? "-" : ((Kept) row[0]).value());
        }
        add(method.getExceptionTypes()[0].getSimpleName());
        AnnotatedElement element = method;
        add(element.getAnnotation(Kept.class).value());
        add(Every.class.getDeclaredMethod("i").getDefaultValue());
        add(Every.class.getDeclaredMethod("color").getDefaultValue());
        add(((Nested) Every.class.getDeclaredMethod("nested").getDefaultValue()).value());
        add(Nested.class.getDeclaredMethod("value").getDefaultValue());
        add(Passed.class.getAnnotation(Retention.class).value());
        add(Passed.class.isAnnotationPresent(Inherited.class));
        add(Use.class.getAnnotation(Target.class).value()[0]);

        for (java.lang.reflect.Parameter p : method.getParameters())
            add(p.getName() + " " + p.getType().getSimpleName() + " " + p.getModifiers() + " " + p.getDeclaredAnnotations().length);
        Method typed = Members.class.getDeclaredMethod("typed", int.class);
        add(typed.getAnnotatedReturnType().getAnnotation(Use.class).value());
        add(typed.getAnnotatedParameterTypes()[0].getAnnotation(Use.class).value());
        add(typed.getAnnotatedExceptionTypes()[0].getAnnotation(Use.class).value());
        // ByteBuddy asks through reflection, on a static nested class's constructor among others.
        add(ctor.getAnnotatedReceiverType()); add(typed.getAnnotatedReceiverType() != null);
        add(java.lang.reflect.Executable.class.getMethod("getAnnotatedReceiverType").invoke(ctor));
        add(method.getParameters()[0].isNamePresent());

        // Nashorn's own pattern: an enum of the annotation read off a class in a static initializer.
        Function<Class<?>, Object> read = c -> c.getAnnotation(Kept.class);
        add(read.apply(Base.class) != null);
        add(Annotation.class.isInstance(Base.class.getAnnotation(Kept.class)));
        add(Base.class.getAnnotation(Kept.class).hashCode() != 0);
        // EnclosingMethod: what local and anonymous classes say about where they were declared
        class Local {}
        add(Local.class.isLocalClass() + "," + Local.class.isMemberClass() + "," + Local.class.getSimpleName());
        add(new Object() {}.getClass().isAnonymousClass());
        add(new Declared().made.getClass().isAnonymousClass());
        add(Declared.initial.getClass().isLocalClass());
        add(Members.class.isLocalClass() + "," + Members.class.isMemberClass());
        throw new RuntimeException(out.toString());
    }

    static class Declared {
        static final Object initial = new Object() {};
        final Object made;
        Declared() { made = new Object() {}; }
    }

    interface Function<A, B> { B apply(A a); }
}
