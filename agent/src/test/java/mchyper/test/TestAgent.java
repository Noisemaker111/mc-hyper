// Test-only java agent (bun agent/build.ts test runs the suite with it): hands Instrumentation to tracking pass 2, which retransforms the fixture entity class to put the position barrier on it.
package mchyper.test;

import java.lang.instrument.Instrumentation;

public final class TestAgent {
    private TestAgent() {}

    public static void premain(String args, Instrumentation inst) { mchyper.patch.TrackPass2.inst = inst; }
}
