// The stage split must work whatever names the loader runs with: obfuscated (vanilla), SRG methods (Forge 1.20.1) or
// Mojang names already at runtime (NeoForge 1.21.1, where ATM10's Super-Heavy profile came out 96% "idle").
import { expect, test } from "bun:test";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Deobf } from "./deobf.ts";
import { summariseProfile } from "./profile.ts";

const dir = mkdtempSync(join(tmpdir(), "prof-"));
const mappings = join(dir, "server.txt");
writeFileSync(mappings, [
  "net.minecraft.server.MinecraftServer -> net.minecraft.server.MinecraftServer:",
  "    void tickServer(java.util.function.BooleanSupplier) -> a",
  "net.minecraft.server.level.ChunkMap$TrackedEntity -> asx$b:",
  "    void updatePlayer(net.minecraft.server.level.ServerPlayer) -> a",
  "net.minecraft.server.level.ServerPlayer -> atb:",
  "net.minecraft.server.network.ServerGamePacketListenerImpl -> awc:",
  "    void handleMovePlayer(net.minecraft.network.protocol.game.ServerboundMovePlayerPacket) -> a",
  "",
].join("\n"));

test("Mojang-named, JDK and mod frames get the short form the stage rules match", () => {
  const d = new Deobf(mappings);
  expect(d.frame("net/minecraft/server/level/ChunkMap$TrackedEntity.updatePlayer(Lnet/minecraft/server/level/ServerPlayer;)V_[j]")).toBe("ChunkMap$TrackedEntity.updatePlayer_[j]");
  expect(d.frame("asx$b.a(Latb;)V")).toBe("ChunkMap$TrackedEntity.updatePlayer");
  expect(d.frame("java/util/IdentityHashMap.containsKey(Ljava/lang/Object;)Z")).toBe("java.util.IdentityHashMap.containsKey");
  expect(d.frame("net/geforcemods/securitycraft/misc/BlockEntityTracker.getTrackedBlockEntities(Lnet/minecraft/world/level/Level;)Ljava/util/List;")).toBe("net.geforcemods.securitycraft.misc.BlockEntityTracker.getTrackedBlockEntities");
  expect(d.frame("net/minecraft/server/level/MchyperTrackOps.0x0000779abe058400.ez()V")).toBe("MchyperTrackOps.ez");
  expect(d.frame("/usr/lib/x86_64-linux-gnu/libc.so")).toBe("/usr/lib/x86_64-linux-gnu/libc.so");
  expect(d.frame("vtable stub")).toBe("vtable stub");
});

test("tracking done for move packets between ticks on a Mojang-named server is tracking, and mod code owns its samples", () => {
  const cap = join(dir, "neo.collapsed");
  const base = "[Server thread tid=1];java/lang/Thread.run()V;net/minecraft/server/MinecraftServer.runServer()V";
  const move = `${base};net/minecraft/server/MinecraftServer.waitUntilNextTick()V;net/minecraft/server/MinecraftServer.managedBlock(Ljava/util/function/BooleanSupplier;)V;net/minecraft/network/protocol/PacketUtils.lambda$ensureRunningOnSameThread$0()V;net/minecraft/server/network/ServerGamePacketListenerImpl.handleMovePlayer(Lnet/minecraft/network/protocol/game/ServerboundMovePlayerPacket;)V;net/minecraft/server/level/ChunkMap.move(Lnet/minecraft/server/level/ServerPlayer;)V;net/minecraft/server/level/ChunkMap$TrackedEntity.updatePlayer(Lnet/minecraft/server/level/ServerPlayer;)V`;
  writeFileSync(cap, [
    `${move};java/util/IdentityHashMap.containsKey(Ljava/lang/Object;)Z 60`,
    `${move};net/geforcemods/securitycraft/misc/BlockEntityTracker.getTrackedBlockEntities(Lnet/minecraft/world/level/Level;)Ljava/util/List; 30`,
    `${base};net/minecraft/server/MinecraftServer.waitUntilNextTick()V;java/lang/Thread.sleep(J)V 10`,
    `${move};net/minecraft/server/level/ChunkMap$TrackedEntity.handler$zza000$arsnouveau$onUpdatePlayer(Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfo;)V;java/util/HashMap.get(Ljava/lang/Object;)Ljava/lang/Object; 5`,
    "",
  ].join("\n"));
  const p = summariseProfile(cap, mappings, undefined, 1, 1);
  const stage = Object.fromEntries(p.stages.map((s) => [s.stage, s.msPerTick]));
  expect(stage["between ticks: entity tracking + update packets"]).toBe(95);
  expect(p.owners.find((o) => o.owner === "mixin: arsnouveau")?.msPerTick).toBe(5);
  expect(stage["between ticks: idle: waiting for next tick"]).toBe(10);
  expect(p.owners.find((o) => o.owner === "net.geforcemods.securitycraft")?.msPerTick).toBe(30);
});
