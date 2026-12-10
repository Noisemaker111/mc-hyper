// Experiment agent (Track 3, never shipped): runs the server's Netty socket on io_uring instead of epoll, to A/B the
// transport alone. Hooks only Netty's own API, no game names: AbstractBootstrap.channel(Class) and
// ServerBootstrap.group(EventLoopGroup, EventLoopGroup) get, at entry, their arguments passed through a Function kept in
// System properties (java.base is visible from every class loader; the game's bundler gives Netty a loader that cannot
// see this agent). The Function loads Netty's io_uring transport in a child of Netty's own loader and maps
// EpollServerSocketChannel -> IOUringServerSocketChannel, EpollEventLoopGroup -> IOUringEventLoopGroup.
// Args: one or more `4.1.97=a.jar:b.jar` (the Netty version a transport build was compiled against = its jars). The agent
// reads the server's Netty version from Netty's own META-INF/io.netty.versions.properties and uses the newest build
// that is not newer; none fits = unpatched.
package mchyper.netswap;

import java.io.File;
import java.io.InputStream;
import java.lang.instrument.*;
import java.lang.reflect.Constructor;
import java.net.URL;
import java.net.URLClassLoader;
import java.security.ProtectionDomain;
import java.util.Enumeration;
import java.util.Map;
import java.util.Properties;
import java.util.TreeMap;
import java.util.concurrent.ThreadFactory;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Function;
import org.objectweb.asm.*;

public final class NetSwap implements ClassFileTransformer, Function<Object, Object> {
  static final String KEY = "mchyper.netswap";
  /** built-on Netty version (as a sortable long) -> that build's jars */
  private final TreeMap<Long, URL[]> builds;
  private volatile ClassLoader uringLoader;

  private NetSwap(TreeMap<Long, URL[]> builds) { this.builds = builds; }

  /** "4.1.82.Final" -> 4_001_082 (major, minor, patch); -1 if unparsable */
  static long ver(String v) {
    String[] p = v.split("[.]");
    try { return Long.parseLong(p[0]) * 1_000_000L + Long.parseLong(p[1]) * 1_000L + Long.parseLong(p[2]); }
    catch (RuntimeException e) { return -1; }
  }

  public static void premain(String args, Instrumentation inst) throws Exception {
    TreeMap<Long, URL[]> builds = new TreeMap<>();
    if (args != null) for (String kv : args.split(",")) {
      int eq = kv.indexOf('=');
      if (eq < 0) continue;
      String[] ps = kv.substring(eq + 1).split(":");
      URL[] urls = new URL[ps.length];
      for (int i = 0; i < ps.length; i++) urls[i] = new File(ps[i]).toURI().toURL();
      builds.put(ver(kv.substring(0, eq)), urls);
    }
    NetSwap s = new NetSwap(builds);
    System.getProperties().put(KEY, s);
    inst.addTransformer(s);
    System.err.println("[mchyper-netswap] will run the server socket on io_uring if a build fits (" + args + ")");
  }

  /** The server's netty-transport version, from the properties file every Netty jar carries. */
  static long nettyVersion(ClassLoader netty) throws Exception {
    Enumeration<URL> e = netty.getResources("META-INF/io.netty.versions.properties");
    while (e.hasMoreElements()) {
      Properties p = new Properties();
      try (InputStream in = e.nextElement().openStream()) { p.load(in); }
      String v = p.getProperty("netty-transport.version");
      if (v != null) return ver(v);
    }
    return -1;
  }

  private ClassLoader loaderFor(Object nettyThing) throws Exception {
    if (uringLoader == null) synchronized (this) {
      if (uringLoader == null) {
        ClassLoader netty = (nettyThing instanceof Class ? (Class<?>) nettyThing : nettyThing.getClass()).getClassLoader();
        long nv = nettyVersion(netty);
        Map.Entry<Long, URL[]> b = nv < 0 ? null : builds.floorEntry(nv);
        if (b == null) throw new IllegalStateException("no io_uring build fits server Netty " + nv + " (have " + builds.keySet() + ")");
        System.err.println("[mchyper-netswap] server Netty " + nv + ", using the io_uring build made on " + b.getKey());
        uringLoader = new Child(b.getValue(), netty);
      }
    }
    return uringLoader;
  }

  /** Netty binds a native library to the loader that resolves io.netty.util.internal.NativeLibraryUtil; JNI_OnLoad then
   * finds the transport's classes through that loader. So this loader defines its own copy (bytes from Netty's jar)
   * instead of delegating, and the .so lands here, where the io_uring classes are visible. */
  static final class Child extends URLClassLoader {
    Child(URL[] u, ClassLoader parent) { super(u, parent); }

    @Override
    protected Class<?> loadClass(String n, boolean resolve) throws ClassNotFoundException {
      if (!n.equals("io.netty.util.internal.NativeLibraryUtil")) return super.loadClass(n, resolve);
      synchronized (getClassLoadingLock(n)) {
        Class<?> c = findLoadedClass(n);
        if (c != null) return c;
        try (java.io.InputStream in = getParent().getResourceAsStream(n.replace('.', '/') + ".class")) {
          if (in == null) throw new ClassNotFoundException(n);
          java.io.ByteArrayOutputStream out = new java.io.ByteArrayOutputStream();
          byte[] b = new byte[8192];
          for (int r; (r = in.read(b)) > 0; ) out.write(b, 0, r);
          byte[] bytes = out.toByteArray();
          return defineClass(n, bytes, 0, bytes.length);
        } catch (java.io.IOException e) {
          throw new ClassNotFoundException(n, e);
        }
      }
    }
  }

  private volatile Boolean ready;
  private final java.util.IdentityHashMap<Object, Object> groups = new java.util.IdentityHashMap<>();

  /** Both or neither: the channel and the group are swapped only if Netty's IOUring says the transport loaded. */
  private boolean ready(Object nettyThing) {
    if (ready == null) synchronized (this) {
      if (ready == null) {
        try {
          Class<?> u = Class.forName("io.netty.incubator.channel.uring.IOUring", true, loaderFor(nettyThing));
          ready = (Boolean) u.getMethod("isAvailable").invoke(null);
          if (!ready) {
            System.err.println("[mchyper-netswap] io_uring unavailable, keeping epoll:");
            ((Throwable) u.getMethod("unavailabilityCause").invoke(null)).printStackTrace();
          }
        } catch (Throwable t) {
          System.err.println("[mchyper-netswap] io_uring transport failed to load, keeping epoll:");
          t.printStackTrace();
          ready = false;
        }
      }
    }
    return ready;
  }

  /** Called from the patched Netty methods with each argument; returns the io_uring equivalent or the argument itself. */
  @Override
  public Object apply(Object o) {
    try {
      if (o == null || !(o.getClass().getName().equals("io.netty.channel.epoll.EpollEventLoopGroup")
          || (o instanceof Class && ((Class<?>) o).getName().equals("io.netty.channel.epoll.EpollServerSocketChannel")))) return o;
      if (!ready(o)) return o;
      if (o instanceof Class) {
        Class<?> c = Class.forName("io.netty.incubator.channel.uring.IOUringServerSocketChannel", true, loaderFor(o));
        System.err.println("[mchyper-netswap] server channel -> " + c.getName());
        return c;
      }
      synchronized (groups) {
        Object done = groups.get(o); // group(g) calls group(g, g): the same epoll group maps to the same io_uring group
        if (done != null) return done;
        int n = (Integer) o.getClass().getMethod("executorCount").invoke(o);
        Class<?> g = Class.forName("io.netty.incubator.channel.uring.IOUringEventLoopGroup", true, loaderFor(o));
        Constructor<?> k = g.getConstructor(int.class, ThreadFactory.class);
        final AtomicInteger seq = new AtomicInteger();
        ThreadFactory tf = r -> { Thread t = new Thread(r, "Netty IOUring Server IO #" + seq.getAndIncrement()); t.setDaemon(true); return t; };
        Object grp = k.newInstance(n, tf);
        System.err.println("[mchyper-netswap] event loop group (" + n + " threads) -> " + g.getName());
        groups.put(o, grp);
        return grp;
      }
    } catch (Throwable t) {
      System.err.println("[mchyper-netswap] kept epoll: " + t);
    }
    return o;
  }

  @Override
  public byte[] transform(ClassLoader loader, String name, Class<?> cls, ProtectionDomain pd, byte[] bytes) {
    final boolean channel = "io/netty/bootstrap/AbstractBootstrap".equals(name);
    final boolean group = "io/netty/bootstrap/ServerBootstrap".equals(name);
    if (!channel && !group) return null;
    ClassReader cr = new ClassReader(bytes);
    ClassWriter cw = new ClassWriter(cr, ClassWriter.COMPUTE_MAXS);
    cr.accept(new ClassVisitor(Opcodes.ASM9, cw) {
      @Override
      public MethodVisitor visitMethod(int acc, String m, String desc, String sig, String[] ex) {
        MethodVisitor mv = super.visitMethod(acc, m, desc, sig, ex);
        final int[] slots;
        final String[] types;
        if (channel && m.equals("channel") && desc.equals("(Ljava/lang/Class;)Lio/netty/bootstrap/AbstractBootstrap;")) { slots = new int[] {1}; types = new String[] {"java/lang/Class"}; }
        else if (group && m.equals("group") && desc.equals("(Lio/netty/channel/EventLoopGroup;Lio/netty/channel/EventLoopGroup;)Lio/netty/bootstrap/ServerBootstrap;")) { slots = new int[] {1, 2}; types = new String[] {"io/netty/channel/EventLoopGroup", "io/netty/channel/EventLoopGroup"}; }
        else return mv;
        return new MethodVisitor(Opcodes.ASM9, mv) {
          @Override
          public void visitCode() {
            super.visitCode();
            for (int i = 0; i < slots.length; i++) {
              // arg = (T) ((Function) System.getProperties().get(KEY)).apply(arg)   -- only if the key is set
              Label skip = new Label();
              super.visitMethodInsn(Opcodes.INVOKESTATIC, "java/lang/System", "getProperties", "()Ljava/util/Properties;", false);
              super.visitLdcInsn(KEY);
              super.visitMethodInsn(Opcodes.INVOKEVIRTUAL, "java/util/Properties", "get", "(Ljava/lang/Object;)Ljava/lang/Object;", false);
              super.visitInsn(Opcodes.DUP);
              Label have = new Label();
              super.visitJumpInsn(Opcodes.IFNONNULL, have);
              super.visitInsn(Opcodes.POP);
              super.visitJumpInsn(Opcodes.GOTO, skip);
              super.visitLabel(have);
              super.visitTypeInsn(Opcodes.CHECKCAST, "java/util/function/Function");
              super.visitVarInsn(Opcodes.ALOAD, slots[i]);
              super.visitMethodInsn(Opcodes.INVOKEINTERFACE, "java/util/function/Function", "apply", "(Ljava/lang/Object;)Ljava/lang/Object;", true);
              super.visitTypeInsn(Opcodes.CHECKCAST, types[i]);
              super.visitVarInsn(Opcodes.ASTORE, slots[i]);
              super.visitLabel(skip);
            }
          }
        };
      }
    }, 0);
    System.err.println("[mchyper-netswap] hooked " + name);
    return cw.toByteArray();
  }
}
