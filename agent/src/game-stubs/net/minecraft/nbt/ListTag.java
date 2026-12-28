// Compile-time shape of the game's class; never packed.
package net.minecraft.nbt;

/** The constructor is opened by patch/SavePatch. */
public class ListTag extends java.util.AbstractList<Tag> implements Tag {
    public ListTag(java.util.List<Tag> of, byte type) {}
    public byte getElementType() { return 0; }
    public Tag get(int i) { return null; }
    public int size() { return 0; }
    public void add(int i, Tag t) {}
}
