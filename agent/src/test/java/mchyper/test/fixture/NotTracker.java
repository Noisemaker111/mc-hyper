// Fixture decoy: a set with add/remove but no distance test; must not be taken for the tracker.
package mchyper.test.fixture;

import java.util.*;

public class NotTracker {
    private final Set<Object> s = new HashSet<Object>();

    public void toggle(Object o) { if (!s.add(o)) s.remove(o); }

    public void each(Object packet) { for (Iterator<Object> it = s.iterator(); it.hasNext(); ) it.next(); }
}
