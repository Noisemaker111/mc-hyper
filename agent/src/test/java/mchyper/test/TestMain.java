// Test entry: defines the hidden bridge classes the way the agent does, before Tests (whose verification needs them) loads.
package mchyper.test;

public final class TestMain {
    public static void main(String[] a) throws Throwable {
        mchyper.bridge.Bridge.minDeflate = 0; // unit tests exercise every size on the backend
        if (!mchyper.bridge.Bridge.defineHidden()) throw new IllegalStateException(mchyper.bridge.Bridge.hiddenStatus());
        Class.forName("mchyper.test.Tests").getMethod("main", String[].class).invoke(null, (Object) a);
    }
}
