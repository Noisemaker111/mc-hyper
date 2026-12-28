// A modded server's start keeps Java's optimising compiler busier than anything else on the machine, mostly with code that runs for a minute and
// never again. While it starts, that compiler takes on less at a time and only what has run for longer; once start-up has settled it is as it was,
// since code that runs for hours is worth the full effort. Java has no way to ask for this, so its limits are changed where it keeps them
// (blood-dropin/hotspot.blood), and only where its own management interface agrees on what each of them is.
package mchyper.bridge;

import com.sun.management.HotSpotDiagnosticMXBean;
import com.sun.management.VMOption;
import java.lang.management.*;
import java.nio.ByteBuffer;
import mchyper.agent.Log;

public final class Limits {
    private Limits() {}

    /** How large a much used method may be to be copied into its caller, and after how many calls and rounds of a loop a method is optimised. */
    private static final String[] NAMES = {"FreqInlineSize", "Tier4InvocationThreshold", "Tier4MinInvocationThreshold", "Tier4CompileThreshold"};
    private static final long[] STARTING = {50, 15000, 2000, 40000};
    /** Start-up has settled once this many seconds in a row together brought fewer new classes than this. */
    private static final int QUIET = 10, FEW = 200;

    /** On a thread of its own, which ends with start-up. */
    public static void start() {
        Thread t = new Thread(new Runnable() {
            @Override public void run() {
                try { look(); } catch (Throwable t) { Log.info("compiling while starting: " + t); } // a Java without these classes
            }
        }, "mc-hyper start-up");
        t.setDaemon(true);
        t.start();
    }

    private static void look() {
        long[] at = new long[NAMES.length], was = new long[NAMES.length];
        String why = change(at, was);
        if (!why.isEmpty()) { Log.info("compiling while starting: as Java has it: " + why); return; }
        Log.info("compiling while starting: only what runs long, in smaller pieces");
        long began = System.nanoTime();
        try {
            ClassLoadingMXBean classes = ManagementFactory.getClassLoadingMXBean();
            long[] seen = new long[QUIET];
            for (int i = 0; ; i++) {
                long now = classes.getTotalLoadedClassCount();
                if (i >= QUIET && now - seen[i % QUIET] < FEW) break;
                seen[i % QUIET] = now;
                Thread.sleep(1000);
            }
        } catch (InterruptedException e) { // the server is ending
        } finally {
            back(at, was);
            Log.info("compiling as Java has it again after " + (System.nanoTime() - began) / 1000000000L + " s");
        }
    }

    /** Changes all of them or none; what is in the way, or "". {@code at} and {@code was} get where each is kept and what it was. */
    public static String change(long[] at, long[] was) {
        if (!NativeLib.loaded()) return "no Blood library";
        HotSpotDiagnosticMXBean java;
        try { java = ManagementFactory.getPlatformMXBean(HotSpotDiagnosticMXBean.class); }
        catch (Throwable t) { return "not HotSpot (" + t + ")"; }
        if (java == null) return "not HotSpot";
        for (int i = 0; i < NAMES.length; i++) {
            VMOption o;
            try { o = java.getVMOption(NAMES[i]); }
            catch (IllegalArgumentException e) { return "it has no " + NAMES[i]; }
            if (o.getOrigin() != VMOption.Origin.DEFAULT) return "the owner set " + NAMES[i];
            ByteBuffer name = ByteBuffer.allocateDirect(NAMES[i].length());
            for (int c = 0; c < NAMES[i].length(); c++) name.put((byte) NAMES[i].charAt(c));
            at[i] = HotspotNative.find(Native.address(name), NAMES[i].length());
            if (at[i] == 0 || at[i] == 1) return "it does not say where " + NAMES[i] + " is";
            was[i] = HotspotNative.swap(at[i], 0, 0) - 2;
            if (!o.getValue().equals(Long.toString(was[i]))) return NAMES[i] + " is " + o.getValue() + ", and " + was[i] + " where it should be kept";
        }
        for (int i = 0; i < NAMES.length; i++) HotspotNative.swap(at[i], STARTING[i], 1);
        for (int i = 0; i < NAMES.length; i++) if (!java.getVMOption(NAMES[i]).getValue().equals(Long.toString(STARTING[i]))) {
            back(at, was);
            return NAMES[i] + " did not take";
        }
        return "";
    }

    public static void back(long[] at, long[] was) { for (int i = 0; i < at.length; i++) HotspotNative.swap(at[i], was[i], 1); }
}
