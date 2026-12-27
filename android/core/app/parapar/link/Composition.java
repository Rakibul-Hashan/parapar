package app.parapar.link;

/** The word that a keyboard is still working on, and how to change what was typed of it. */
public final class Composition {
    private String current = "";
    private String added = "";

    /** Returns how many characters have to be deleted before `added` is typed. */
    public int replace(String text) {
        int same = 0;
        int most = Math.min(current.length(), text.length());
        while (same < most && current.charAt(same) == text.charAt(same)) {
            same++;
        }
        // Not in the middle of a character that takes two units.
        if (same > 0 && Character.isHighSurrogate(current.charAt(same - 1))) {
            same--;
        }
        int deleted = current.codePointCount(same, current.length());
        added = text.substring(same);
        current = text;
        return deleted;
    }

    public String added() {
        return added;
    }

    /** What was typed stays, and the next text is new. */
    public void finish() {
        current = "";
    }
}
