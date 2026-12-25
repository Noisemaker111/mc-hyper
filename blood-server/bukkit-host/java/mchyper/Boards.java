package mchyper;

import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.util.LinkedHashSet;
import java.util.Optional;
import java.util.Set;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.game.ClientGamePacketListener;
import net.minecraft.network.protocol.game.ClientboundResetScorePacket;
import net.minecraft.network.protocol.game.ClientboundSetDisplayObjectivePacket;
import net.minecraft.network.protocol.game.ClientboundSetObjectivePacket;
import net.minecraft.network.protocol.game.ClientboundSetPlayerTeamPacket;
import net.minecraft.network.protocol.game.ClientboundSetScorePacket;
import net.minecraft.world.scores.DisplaySlot;
import net.minecraft.world.scores.Objective;
import net.minecraft.world.scores.PlayerScoreEntry;
import net.minecraft.world.scores.PlayerTeam;
import net.minecraft.world.scores.Score;
import net.minecraft.world.scores.ScoreHolder;
import org.bukkit.Bukkit;
import org.bukkit.craftbukkit.scoreboard.CraftScoreboard;
import org.bukkit.scoreboard.ScoreboardManager;

/**
 * Plugins' scoreboards: CraftBukkit's own scoreboard, objective, team and score classes over a Minecraft
 * scoreboard that tells the players looking at it what changed, as {@code ServerScoreboard} does.
 * Nothing is saved, and the server itself fills no criterion such as health.
 */
final class Boards implements ScoreboardManager {
    static final Boards manager = new Boards();
    private static Board main;

    public org.bukkit.scoreboard.Scoreboard getMainScoreboard() { return main().bukkit; }

    public org.bukkit.scoreboard.Scoreboard getNewScoreboard() { return new Board().bukkit; }

    private static synchronized Board main() {
        if (main == null) {
            main = new Board();
            for (var player : Bukkit.getOnlinePlayers()) {
                if (((PlayerBase) player).board == null) main.viewers.add((PlayerBase) player);
            }
        }
        return main;
    }

    static org.bukkit.scoreboard.Scoreboard of(PlayerBase player) {
        return (player.board == null ? main() : (Board) player.board).bukkit;
    }

    /** Swaps what the player sees: the old board is cleared from the client and the new one sent. */
    static void show(PlayerBase player, org.bukkit.scoreboard.Scoreboard shown) {
        net.minecraft.world.scores.Scoreboard handle = ((CraftScoreboard) shown).getHandle();
        if (!(handle instanceof Board next)) throw new IllegalArgumentException("A scoreboard of another server");
        Board old = player.board == null ? main : (Board) player.board;
        if (old == next) return;
        if (old != null) {
            old.viewers.remove(player);
            old.clear(player);
        }
        player.board = next == main ? null : next;
        next.viewers.add(player);
        next.send(player);
    }

    static synchronized void join(PlayerBase player) {
        if (main == null) return;
        main.viewers.add(player);
        main.send(player);
    }

    static synchronized void forget(PlayerBase player) {
        Board board = player.board == null ? main : (Board) player.board;
        if (board != null) board.viewers.remove(player);
    }

    private static final class Board extends net.minecraft.world.scores.Scoreboard {
        final Set<PlayerBase> viewers = new LinkedHashSet<>();
        final org.bukkit.scoreboard.Scoreboard bukkit;

        Board() {
            try {
                Constructor<CraftScoreboard> wrap = CraftScoreboard.class.getDeclaredConstructor(net.minecraft.world.scores.Scoreboard.class);
                wrap.setAccessible(true);
                CraftScoreboard wrapped = wrap.newInstance(this);
                // Otherwise a criterion other than dummy registers with a server there is none of.
                Field registered = CraftScoreboard.class.getDeclaredField("registeredGlobally");
                registered.setAccessible(true);
                registered.setBoolean(wrapped, true);
                bukkit = wrapped;
            } catch (ReflectiveOperationException e) {
                throw new IllegalStateException(e);
            }
        }

        private void tell(Packet<? super ClientGamePacketListener> packet) {
            for (PlayerBase viewer : viewers) Packets.send(viewer, packet);
        }

        void send(PlayerBase to) {
            for (PlayerTeam team : getPlayerTeams()) Packets.send(to, ClientboundSetPlayerTeamPacket.createAddOrModifyPacket(team, true));
            for (Objective objective : getObjectives()) {
                Packets.send(to, new ClientboundSetObjectivePacket(objective, ClientboundSetObjectivePacket.METHOD_ADD));
                for (PlayerScoreEntry score : listPlayerScores(objective)) {
                    Packets.send(to, new ClientboundSetScorePacket(score.owner(), objective.getName(), score.value(),
                            Optional.ofNullable(score.display()), Optional.ofNullable(score.numberFormatOverride())));
                }
            }
            for (DisplaySlot slot : DisplaySlot.values()) {
                Objective shown = getDisplayObjective(slot);
                if (shown != null) Packets.send(to, new ClientboundSetDisplayObjectivePacket(slot, shown));
            }
        }

        void clear(PlayerBase from) {
            for (PlayerTeam team : getPlayerTeams()) Packets.send(from, ClientboundSetPlayerTeamPacket.createRemovePacket(team));
            for (Objective objective : getObjectives()) {
                Packets.send(from, new ClientboundSetObjectivePacket(objective, ClientboundSetObjectivePacket.METHOD_REMOVE));
            }
        }

        @Override public void onObjectiveAdded(Objective objective) {
            tell(new ClientboundSetObjectivePacket(objective, ClientboundSetObjectivePacket.METHOD_ADD));
        }

        @Override public void onObjectiveChanged(Objective objective) {
            tell(new ClientboundSetObjectivePacket(objective, ClientboundSetObjectivePacket.METHOD_CHANGE));
        }

        @Override public void onObjectiveRemoved(Objective objective) {
            tell(new ClientboundSetObjectivePacket(objective, ClientboundSetObjectivePacket.METHOD_REMOVE));
        }

        @Override public void setDisplayObjective(DisplaySlot slot, Objective objective) {
            super.setDisplayObjective(slot, objective);
            tell(new ClientboundSetDisplayObjectivePacket(slot, objective));
        }

        @Override protected void onScoreChanged(ScoreHolder holder, Objective objective, Score score) {
            tell(new ClientboundSetScorePacket(holder.getScoreboardName(), objective.getName(), score.value(),
                    Optional.ofNullable(score.display()), Optional.ofNullable(score.numberFormat())));
        }

        @Override public void onPlayerRemoved(ScoreHolder holder) {
            tell(new ClientboundResetScorePacket(holder.getScoreboardName(), null));
        }

        @Override public void onPlayerScoreRemoved(ScoreHolder holder, Objective objective) {
            tell(new ClientboundResetScorePacket(holder.getScoreboardName(), objective.getName()));
        }

        @Override public void onTeamAdded(PlayerTeam team) {
            tell(ClientboundSetPlayerTeamPacket.createAddOrModifyPacket(team, true));
        }

        @Override public void onTeamChanged(PlayerTeam team) {
            tell(ClientboundSetPlayerTeamPacket.createAddOrModifyPacket(team, false));
        }

        @Override public void onTeamRemoved(PlayerTeam team) { tell(ClientboundSetPlayerTeamPacket.createRemovePacket(team)); }

        @Override public boolean addPlayerToTeam(String name, PlayerTeam team) {
            boolean added = super.addPlayerToTeam(name, team);
            if (added) tell(ClientboundSetPlayerTeamPacket.createPlayerPacket(team, name, ClientboundSetPlayerTeamPacket.Action.ADD));
            return added;
        }

        @Override public void removePlayerFromTeam(String name, PlayerTeam team) {
            super.removePlayerFromTeam(name, team);
            tell(ClientboundSetPlayerTeamPacket.createPlayerPacket(team, name, ClientboundSetPlayerTeamPacket.Action.REMOVE));
        }
    }
}
