// Synthetic mod fixture for Server Map F1 tests: visited ArrayList + LinkedList worklist walk (like network rebuilds).
package mchyper.test.fixture;

import java.util.*;

public final class F1Fixture {
    public static List<String> walk(int n) {
        List<String> visited = new ArrayList<String>();
        LinkedList<String> queue = new LinkedList<String>();
        queue.add("node-0");
        while (!queue.isEmpty()) {
            String cur = queue.poll();
            if (!visited.contains(cur)) visited.add(cur);
            int id = Integer.parseInt(cur.substring(5));
            int next1 = id + 1;
            int next2 = id + 2;
            if (next1 < n) {
                String s1 = "node-" + next1;
                if (!visited.contains(s1) && !queue.contains(s1)) queue.add(s1);
            }
            if (next2 < n) {
                String s2 = "node-" + next2;
                if (!visited.contains(s2) && !queue.contains(s2)) queue.add(s2);
            }
        }
        return visited;
    }

    public static String listClasses() {
        List<String> a = new ArrayList<String>();
        LinkedList<String> b = new LinkedList<String>();
        return a.getClass().getName() + "|" + b.getClass().getName();
    }
}
