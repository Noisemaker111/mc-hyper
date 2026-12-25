package mchyper;

/**
 * The plugin VM's way out: the server reads what goes through the {@code log} native. A message to
 * a player is U+0001, target name ("*" for everyone, "" for console), U+0001, text.
 */
public final class Log {
    static final java.util.HashSet<String> ops = new java.util.HashSet<>();

    public static native void log(String line);

    static void send(String target, String message) {
        log("\u0001" + target + "\u0001" + message);
    }

    private static final java.util.Set<String> warned = java.util.concurrent.ConcurrentHashMap.newKeySet();

    /** Something done only in part, said the first time. */
    static void once(String warning) {
        if (warned.add(warning)) log("[warning/MC Hyper] " + warning);
    }

    /** An API call a plugin made that MC Hyper does not serve yet: fail loudly, by name. */
    public static UnsupportedOperationException missing(String method) {
        log("[severe/MC Hyper] not implemented: " + method);
        return new UnsupportedOperationException("MC Hyper does not implement " + method + " yet");
    }

    /** A throwable as the server log shows it; answers its root cause in one line. */
    static String report(Throwable t) {
        while (t.getCause() != null && t.getCause() != t) {
            log("  " + t);
            t = t.getCause();
        }
        log("  " + t);
        StackTraceElement[] frames = t.getStackTrace();
        for (int i = 0; i < frames.length && i < 16; i++) log("    at " + frames[i]);
        return t.toString();
    }

    /** The server's log, as Paper routes java.util.logging: one "[level/logger] message" line per record. */
    static void install() {
        java.util.logging.Logger root = java.util.logging.Logger.getLogger("");
        for (java.util.logging.Handler h : root.getHandlers()) root.removeHandler(h);
        root.addHandler(new java.util.logging.Handler() {
            private final java.util.logging.Formatter formatter = new java.util.logging.SimpleFormatter();

            public void publish(java.util.logging.LogRecord record) {
                String line = "[" + record.getLevel().getName().toLowerCase(java.util.Locale.ROOT) + "/" + record.getLoggerName() + "] " + formatter.formatMessage(record);
                Log.log(line);
                for (Throwable t = record.getThrown(); t != null; t = t.getCause()) {
                    Log.log("  " + t);
                    StackTraceElement[] frames = t.getStackTrace();
                    for (int i = 0; i < frames.length && i < 12; i++) Log.log("    at " + frames[i]);
                }
            }

            public void flush() {}
            public void close() {}
        });
    }
}
