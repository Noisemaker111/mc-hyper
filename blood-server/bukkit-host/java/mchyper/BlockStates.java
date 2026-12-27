package mchyper;

import com.google.common.collect.ArrayTable;
import com.google.common.collect.ForwardingTable;
import com.google.common.collect.HashBasedTable;
import com.google.common.collect.Table;
import java.util.List;
import java.util.Map;
import net.minecraft.world.level.block.state.StateHolder;
import net.minecraft.world.level.block.state.properties.Property;

/**
 * Which state a block or fluid state becomes with one property changed. The game writes that out for each of its 26,000
 * states as it starts, looking every neighbour up by a map of all its properties. An owner's states are made in counting
 * order, so a neighbour is found from the state's own number; and all the states that differ in one property only have the
 * same row for that property, so it is written once. The VM puts {@link #of} in place of
 * {@code StateHolder.populateNeighbours} ({@code host_bodies.blood}).
 */
public final class BlockStates extends ForwardingTable<Property<?>, Comparable<?>, Object> {
    /** An owner's states in order, and its properties: the last one counts fastest. */
    private static final class Owner {
        final Map<?, ?> map;
        final StateHolder<?, ?>[] states;
        final Property<?>[] properties;
        final List<?>[] values;
        /** For each property: how far apart the states of two neighbouring values are, its place in Paper's table, the
         * place of each value in its row there, and the rows by the first state they hold. */
        final int[] strides, places;
        final int[][] ids;
        final StateHolder<?, ?>[][][] rows;
        int next;

        Owner(Map<?, ?> map, Map<?, ?> first) {
            this.map = map;
            states = map.values().toArray(new StateHolder<?, ?>[0]);
            properties = first.keySet().toArray(new Property<?>[0]);
            int count = properties.length;
            values = new List<?>[count];
            strides = new int[count];
            places = new int[count];
            ids = new int[count][];
            rows = new StateHolder<?, ?>[count][states.length][];
            int stride = 1;
            for (int i = count - 1; i >= 0; i--) {
                values[i] = List.copyOf(properties[i].getPossibleValues());
                strides[i] = stride;
                stride *= values[i].size();
                for (Property<?> other : properties) if (other.getId() < properties[i].getId()) places[i]++;
                ids[i] = new int[values[i].size()];
                for (int v = 0; v < ids[i].length; v++) ids[i][v] = id(properties[i], values[i].get(v));
            }
            if (stride != states.length) throw new IllegalStateException("states out of order");
        }

        @SuppressWarnings("unchecked")
        private static <T extends Comparable<T>> int id(Property<T> property, Object value) { return property.getIdFor((T) value); }
    }

    private static Owner last;

    private final Owner owner;
    private final int number;
    /** Paper's {@code ZeroCollidingReferenceStateTable.value_table} of this state. */
    public final StateHolder<?, ?>[][] table;

    private BlockStates(Owner owner, int number) {
        this.owner = owner;
        this.number = number;
        table = new StateHolder<?, ?>[owner.properties.length][];
        for (int i = 0; i < table.length; i++) {
            int stride = owner.strides[i], first = number - number / stride % owner.values[i].size() * stride;
            StateHolder<?, ?>[] row = owner.rows[i][first];
            if (row == null) {
                row = owner.rows[i][first] = new StateHolder<?, ?>[owner.values[i].size()];
                for (int v = 0; v < row.length; v++) row[owner.ids[i][v]] = owner.states[first + v * stride];
            }
            table[owner.places[i]] = row;
        }
    }

    /** The neighbours of {@code state}, the next one of {@code map}'s states in order. */
    public static BlockStates of(StateHolder<?, ?> state, Map<?, ?> map, Map<?, ?> values, Object before) {
        if (before != null) throw new IllegalStateException();
        Owner owner = last;
        if (owner == null || owner.map != map) owner = last = new Owner(map, values);
        int number = owner.next++;
        if (owner.states[number] != state) throw new IllegalStateException("states out of order");
        for (int i = 0; i < owner.properties.length; i++) {
            List<?> all = owner.values[i];
            if (!all.get(number / owner.strides[i] % all.size()).equals(values.get(owner.properties[i]))) throw new IllegalStateException("states out of order");
        }
        if (owner.next == owner.states.length) last = null;
        return new BlockStates(owner, number);
    }

    @Override public Object get(Object property, Object value) {
        for (int i = 0; i < owner.properties.length; i++) {
            if (!owner.properties[i].equals(property)) continue;
            int to = owner.values[i].indexOf(value), from = number / owner.strides[i] % owner.values[i].size();
            return to < 0 || to == from ? null : owner.states[number + (to - from) * owner.strides[i]];
        }
        return null;
    }

    /** The table as the game writes it, for whoever asks for more than one neighbour. */
    @Override protected Table<Property<?>, Comparable<?>, Object> delegate() {
        Table<Property<?>, Comparable<?>, Object> all = HashBasedTable.create();
        for (int i = 0; i < owner.properties.length; i++) {
            for (Object value : owner.values[i]) {
                Object other = get(owner.properties[i], value);
                if (other != null) all.put(owner.properties[i], (Comparable<?>) value, other);
            }
        }
        return all.isEmpty() ? all : ArrayTable.create(all);
    }

    /**
     * {@code net.neoforged.srgutils.MappingFile.remapDescriptor}: each {@code L([^;]+);} of a descriptor with its class
     * renamed, found without a regular expression.
     */
    public static String remapDescriptor(net.neoforged.srgutils.IMappingFile names, String descriptor) {
        StringBuilder out = null;
        int done = 0;
        for (int at = descriptor.indexOf('L'); at >= 0; at = descriptor.indexOf('L', at)) {
            int end = descriptor.indexOf(';', at);
            if (end < 0) break;
            if (end == at + 1) { at++; continue; }
            if (out == null) out = new StringBuilder(descriptor.length() + 16);
            out.append(descriptor, done, at + 1).append(names.remapClass(descriptor.substring(at + 1, end))).append(';');
            done = at = end + 1;
        }
        return out == null ? descriptor : out.append(descriptor, done, descriptor.length()).toString();
    }
}
