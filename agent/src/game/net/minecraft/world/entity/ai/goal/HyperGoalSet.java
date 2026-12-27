// The set a goal selector keeps its goals in, the game's own but that it tells before it is changed.
package net.minecraft.world.entity.ai.goal;

import it.unimi.dsi.fastutil.objects.*;
import java.util.*;

final class HyperGoalSet extends ObjectLinkedOpenHashSet<WrappedGoal> {
    HyperGoals walk;

    private void changing() { if (walk != null) walk.changing(); }

    ObjectListIterator<WrappedGoal> after(WrappedGoal g) { return super.iterator(g); }

    @Override public boolean add(WrappedGoal g) { changing(); return super.add(g); }
    @Override public boolean addAll(Collection<? extends WrappedGoal> c) { changing(); return super.addAll(c); }
    @Override public WrappedGoal addOrGet(WrappedGoal g) { changing(); return super.addOrGet(g); }
    @Override public boolean addAndMoveToFirst(WrappedGoal g) { changing(); return super.addAndMoveToFirst(g); }
    @Override public boolean addAndMoveToLast(WrappedGoal g) { changing(); return super.addAndMoveToLast(g); }
    @Override public boolean remove(Object g) { changing(); return super.remove(g); }
    @Override public WrappedGoal removeFirst() { changing(); return super.removeFirst(); }
    @Override public WrappedGoal removeLast() { changing(); return super.removeLast(); }
    @Override public void clear() { changing(); super.clear(); }
    @Override public boolean trim(int n) { changing(); return super.trim(n); }
    @Override public void ensureCapacity(int n) { changing(); super.ensureCapacity(n); }
    @Override public ObjectListIterator<WrappedGoal> iterator() { return new Each(super.iterator()); }
    @Override public ObjectListIterator<WrappedGoal> iterator(WrappedGoal from) { return new Each(super.iterator(from)); }

    /** The set's own iterator, which removes a goal without a word to the set. */
    private final class Each implements ObjectListIterator<WrappedGoal> {
        private final ObjectListIterator<WrappedGoal> own;
        Each(ObjectListIterator<WrappedGoal> own) { this.own = own; }
        @Override public boolean hasNext() { return own.hasNext(); }
        @Override public WrappedGoal next() { return own.next(); }
        @Override public boolean hasPrevious() { return own.hasPrevious(); }
        @Override public WrappedGoal previous() { return own.previous(); }
        @Override public int nextIndex() { return own.nextIndex(); }
        @Override public int previousIndex() { return own.previousIndex(); }
        @Override public void remove() { changing(); own.remove(); }
        @Override public void set(WrappedGoal g) { own.set(g); }
        @Override public void add(WrappedGoal g) { own.add(g); }
    }
}
