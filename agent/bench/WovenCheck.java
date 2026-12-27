// Every class of the game as a modded server has it: Mixin works out a woven class's stack frames again, exact types and all. Each is given to the drop-in in
// that shape, and Java's own verifier goes over what comes out. A patch that only fits the frames in the game's file would stop such a server as it starts.
import java.io.*;
import java.util.*;
import java.util.jar.*;
import org.objectweb.asm.*;

public class WovenCheck extends ClassLoader {
  static final ClassLoader UP = WovenCheck.class.getClassLoader();
  static final Map<String, String[]> KIN = new HashMap<>();

  WovenCheck() { super(UP); }

  static byte[] bytes(String name) throws IOException {
    try (InputStream in = UP.getResourceAsStream(name + ".class")) { return in == null ? null : in.readAllBytes(); }
  }

  /** A class's parent, and "" beside it when it is an interface. */
  static String[] kin(String name) {
    return KIN.computeIfAbsent(name, n -> {
      try {
        byte[] b = bytes(n);
        if (b == null) return new String[] { "java/lang/Object", null };
        ClassReader r = new ClassReader(b);
        return new String[] { r.getSuperName(), (r.getAccess() & Opcodes.ACC_INTERFACE) != 0 ? "" : null };
      } catch (IOException e) { throw new UncheckedIOException(e); }
    });
  }

  static String common(String a, String b) {
    if (kin(a)[1] != null || kin(b)[1] != null) return "java/lang/Object";
    Set<String> up = new HashSet<>();
    for (String c = a; c != null; c = kin(c)[0]) up.add(c);
    for (String c = b; c != null; c = kin(c)[0]) if (up.contains(c)) return c;
    return "java/lang/Object";
  }

  static byte[] woven(byte[] in) {
    ClassWriter w = new ClassWriter(ClassWriter.COMPUTE_FRAMES) { @Override protected String getCommonSuperClass(String a, String b) { return common(a, b); } };
    new ClassReader(in).accept(w, ClassReader.SKIP_FRAMES);
    return w.toByteArray();
  }

  @Override protected Class<?> loadClass(String name, boolean resolve) throws ClassNotFoundException {
    if (!name.startsWith("net.minecraft.") && !name.startsWith("com.mojang.") && !name.startsWith("net.neoforged.")) return super.loadClass(name, resolve);
    synchronized (getClassLoadingLock(name)) {
      Class<?> c = findLoadedClass(name);
      if (c != null) return c;
      try {
        byte[] b = bytes(name.replace('.', '/'));
        if (b == null) throw new ClassNotFoundException(name);
        if (name.startsWith("net.minecraft.")) b = woven(b);
        return defineClass(name, b, 0, b.length);
      } catch (IOException e) { throw new ClassNotFoundException(name, e); }
    }
  }

  /** A method of the game's whose access a patch changed, or null. */
  static String changed(String name, java.lang.reflect.Method[] has) throws IOException {
    int kept = Opcodes.ACC_PUBLIC | Opcodes.ACC_PRIVATE | Opcodes.ACC_PROTECTED | Opcodes.ACC_STATIC | Opcodes.ACC_FINAL | Opcodes.ACC_ABSTRACT;
    Map<String, Integer> was = new HashMap<>();
    new ClassReader(bytes(name)).accept(new ClassVisitor(Opcodes.ASM9) {
      @Override public MethodVisitor visitMethod(int access, String n, String d, String s, String[] e) { was.put(n + d, access & kept); return null; }
    }, ClassReader.SKIP_CODE);
    for (java.lang.reflect.Method m : has) {
      Integer w = was.get(m.getName() + Type.getMethodDescriptor(m));
      if (w != null && w != (m.getModifiers() & kept)) return m.getName();
    }
    return null;
  }

  public static void main(String[] a) throws Exception {
    WovenCheck l = new WovenCheck();
    int fine = 0, bad = 0, gone = 0;
    Set<String> all = new TreeSet<>();
    for (String jar : a[0].split(File.pathSeparator)) try (JarFile j = new JarFile(jar)) {
      for (JarEntry e : Collections.list(j.entries())) if (e.getName().startsWith("net/minecraft/") && e.getName().endsWith(".class")) all.add(e.getName().replace('/', '.').substring(0, e.getName().length() - 6));
    }
    for (String n : all) try {
      Class<?> now = Class.forName(n, false, l);
      java.lang.reflect.Method[] has = now.getDeclaredMethods(); // links it, which verifies it, and runs none of it
      String changed = changed(n.replace('.', '/'), has);
      if (changed != null) throw new IncompatibleClassChangeError(changed + " has another access than the game gave it, so mods that override it or name one alike break: Hooks.door");
      fine++;
    } catch (VerifyError | ClassFormatError | IncompatibleClassChangeError e) {
      bad++;
      System.out.println("REFUSED " + n + ": " + String.valueOf(e.getMessage()).split("Current Frame")[0].replaceAll("\\s+", " "));
    } catch (LinkageError | ClassNotFoundException client) { gone++; } // it names a class only the client has
    System.out.println("WOVEN " + fine + " " + bad + " " + gone);
  }
}
