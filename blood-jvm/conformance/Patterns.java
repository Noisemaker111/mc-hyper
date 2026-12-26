/** `String.replaceFirst` and `replaceAll` with patterns of plain characters and dots, and with those that are more. */
public class Patterns {
    static String shown(String s) { return s == null ? "null" : s.replace("\n", "<n>").replace("\r", "<r>").replace("\u0085", "<85>").replace(" ", "<2028>"); }

    static String both(String text, String find, String put) {
        String out = "";
        for (boolean all : new boolean[] {false, true}) {
            String got;
            try {
                String r = all ? text.replaceAll(find, put) : text.replaceFirst(find, put);
                got = shown(r) + (r == text ? "=" : "");
            } catch (RuntimeException e) { got = e.getClass().getSimpleName(); }
            out += got + (all ? ";" : ",");
        }
        return out;
    }

    public static void main(String[] args) {
        String[] texts = {"", "a", "com/google/gson/Gson", "Lcom/google/gson/Gson;com.google.gson.Gson", "aaaaa", "a\nb a\rb a.b axb", "a\u0085b a b", "café com.x café.x", "😀.x a.x", "x{1}y(z)[w]^$|?*+\\", "a#b a b -,&"};
        String[] finds = {"com/google/gson", "com.google.gson", "a.b", "aa", ".", "..", "x", "", "a|x", "a+", "\\.", "[a-c]", "a{2}", "(a)(.)", "^a", "b$", "#b", "a b", "}", "]", "{", "(", "*", "&"};
        String[] puts = {"", "lib/$", "me.lib.X", "$1", "$0!", "\\$", "\\", "é", "a"};
        StringBuilder out = new StringBuilder();
        int hash = 0, n = 0;
        for (String t : texts) for (String f : finds) for (String p : puts) {
            // An empty pattern parts the two halves of a character outside the BMP, and the VM's strings cannot hold one half (README).
            if (f.isEmpty() && t.codePoints().anyMatch(c -> c > 0xffff)) continue;
            String one = both(t, f, p);
            hash = hash * 31 + one.hashCode();
            n++;
            if (n % 97 == 0) out.append(one).append(' ');
        }
        for (String[] nulls : new String[][] {{null, "a"}, {"a", null}, {"zz", null}, {"a.", null}}) out.append(both("a.b", nulls[0], nulls[1]));
        throw new RuntimeException("R:" + n + " " + hash + " " + out);
    }
}
