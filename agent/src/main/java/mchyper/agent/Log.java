// Agent log: mc-hyper.log in the output folder; only start-up and patch-disabled lines also go to stdout (never stderr, which servers log as errors).
package mchyper.agent;

import java.io.*;
import java.text.SimpleDateFormat;
import java.util.Date;

public final class Log {
    private static PrintStream file;
    private static final SimpleDateFormat TIME = new SimpleDateFormat("HH:mm:ss.SSS");

    private Log() {}

    static synchronized void open(File dir) {
        try {
            dir.mkdirs();
            file = new PrintStream(new FileOutputStream(new File(dir, "mc-hyper.log"), true), true, "UTF-8");
        } catch (IOException e) {
            file = null;
        }
    }

    public static synchronized void info(String msg) {
        if (file != null) file.println(TIME.format(new Date()) + " " + msg);
    }

    /** Also printed on stdout with the [mc-hyper] prefix so the server log shows it. */
    public static synchronized void say(String msg) {
        info(msg);
        System.out.println("[mc-hyper] " + msg);
    }
}
