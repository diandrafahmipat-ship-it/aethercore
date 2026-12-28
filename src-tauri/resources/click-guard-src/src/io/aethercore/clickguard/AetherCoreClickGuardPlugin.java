package io.aethercore.clickguard;

import io.netty.buffer.ByteBuf;
import io.netty.channel.Channel;
import io.netty.channel.ChannelHandler;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.ChannelInboundHandlerAdapter;
import io.netty.channel.ChannelPipeline;
import org.bukkit.Bukkit;
import org.bukkit.entity.Player;
import org.bukkit.event.EventHandler;
import org.bukkit.event.EventPriority;
import org.bukkit.event.Listener;
import org.bukkit.event.player.PlayerJoinEvent;
import org.bukkit.plugin.java.JavaPlugin;

import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.Collections;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.logging.Level;

/**
 * AetherCoreClickGuard — Zero-dependency Netty compatibility guard for Paper/Purpur/Folia/Spigot.
 *
 * <p>Sits immediately before the vanilla {@code decoder} ({@code PacketDecoder}) handler in each
 * player's Netty pipeline (i.e. after {@code decompress} and {@code via-decoder}). For every
 * incoming {@code PLAY} {@code serverbound/minecraft:container_click} packet, it performs a
 * zero-copy trial decode against the server's own {@code ProtocolInfo.codec()}.
 *
 * <ul>
 *   <li>Valid packets pass through untouched with zero behavioral change.</li>
 *   <li>Malformed packets that would otherwise trigger
 *       {@code DecoderException: Failed to decode packet 'serverbound/minecraft:container_click'}
 *       (e.g., third-party Rust clients, cross-version item/component hash mismatches, modded
 *       clients, or truncated {@code HashedStack} payloads) have their optimistic client-side
 *       {@code changedSlots} and {@code carriedItem} hints stripped while preserving the exact
 *       {@code (containerId, slotNum, buttonNum, containerInput)} click header and setting
 *       {@code stateId = -1}. The server then executes the click authoritatively and sends a clean
 *       inventory/crafting resync without disconnecting the player.</li>
 * </ul>
 */
public final class AetherCoreClickGuardPlugin extends JavaPlugin implements Listener {
    private static final String HANDLER_NAME = "aethercore-click-guard";
    private static final String DECODER_NAME = "decoder";

    private final ConcurrentHashMap<UUID, AtomicInteger> rescueCounts = new ConcurrentHashMap<>();

    @Override
    public void onEnable() {
        Bukkit.getPluginManager().registerEvents(this, this);
        int attached = 0;
        for (Player player : Bukkit.getOnlinePlayers()) {
            if (attachToPlayer(player)) {
                attached++;
            }
        }
        getLogger().info(
            "AetherCoreClickGuard v1.0.0 active — protecting crafting & inventory container_click packets"
                + (attached > 0 ? " (attached to " + attached + " online player(s))" : "")
        );
    }

    @Override
    public void onDisable() {
        for (Player player : Bukkit.getOnlinePlayers()) {
            detachFromPlayer(player);
        }
        rescueCounts.clear();
    }

    @EventHandler(priority = EventPriority.LOWEST)
    public void onPlayerJoin(PlayerJoinEvent event) {
        attachToPlayer(event.getPlayer());
    }

    private boolean attachToPlayer(Player player) {
        try {
            Channel channel = resolvePlayerChannel(player);
            if (channel == null) {
                getLogger().warning("Could not resolve Netty channel for " + player.getName());
                return false;
            }
            ChannelPipeline pipeline = channel.pipeline();
            if (pipeline.get(DECODER_NAME) == null) {
                getLogger().warning("Pipeline for " + player.getName() + " missing '" + DECODER_NAME + "' handler");
                return false;
            }
            if (pipeline.get(HANDLER_NAME) != null) {
                pipeline.remove(HANDLER_NAME);
            }
            pipeline.addBefore(
                DECODER_NAME,
                HANDLER_NAME,
                new ClickGuardHandler(this, player.getName(), player.getUniqueId())
            );
            return true;
        } catch (Throwable t) {
            getLogger().log(Level.WARNING, "Failed to attach ClickGuard to " + player.getName(), t);
            return false;
        }
    }

    private void detachFromPlayer(Player player) {
        try {
            Channel channel = resolvePlayerChannel(player);
            if (channel != null && channel.pipeline().get(HANDLER_NAME) != null) {
                channel.pipeline().remove(HANDLER_NAME);
            }
        } catch (Throwable ignored) {
            // Channel may already be closed during shutdown
        }
    }

    /**
     * Resolves a player's Netty {@link Channel} without hardcoding obfuscated NMS field names:
     * {@code CraftPlayer.getHandle() -> ServerGamePacketListenerImpl -> Connection -> Channel}.
     */
    private static Channel resolvePlayerChannel(Player player) throws Exception {
        Method getHandle = player.getClass().getMethod("getHandle");
        Object nmsPlayer = getHandle.invoke(player);
        if (nmsPlayer == null) {
            return null;
        }
        Set<Object> visited = Collections.newSetFromMap(new IdentityHashMap<>());
        return findChannelRecursive(nmsPlayer, 0, 4, visited);
    }

    private static Channel findChannelRecursive(Object obj, int depth, int maxDepth, Set<Object> visited) {
        if (obj == null || depth > maxDepth || !visited.add(obj)) {
            return null;
        }
        if (obj instanceof Channel ch) {
            return ch;
        }
        Class<?> cls = obj.getClass();
        String clsName = cls.getName();
        // Only traverse Minecraft/Paper/CraftBukkit networking objects (avoid scanning worlds/inventories)
        if (depth > 0 && !isNetworkTraversalCandidate(clsName)) {
            return null;
        }

        // First pass: direct Channel field on this object
        for (Class<?> c = cls; c != null && c != Object.class; c = c.getSuperclass()) {
            for (Field f : c.getDeclaredFields()) {
                if (Modifier.isStatic(f.getModifiers())) {
                    continue;
                }
                if (Channel.class.isAssignableFrom(f.getType())) {
                    try {
                        f.setAccessible(true);
                        Object val = f.get(obj);
                        if (val instanceof Channel ch) {
                            return ch;
                        }
                    } catch (Throwable ignored) {
                        // continue searching
                    }
                }
            }
        }

        // Second pass: recurse into likely network listener / connection fields
        for (Class<?> c = cls; c != null && c != Object.class; c = c.getSuperclass()) {
            for (Field f : c.getDeclaredFields()) {
                if (Modifier.isStatic(f.getModifiers()) || f.getType().isPrimitive()) {
                    continue;
                }
                String ft = f.getType().getName();
                if (!isNetworkTraversalCandidate(ft)) {
                    continue;
                }
                try {
                    f.setAccessible(true);
                    Object next = f.get(obj);
                    Channel found = findChannelRecursive(next, depth + 1, maxDepth, visited);
                    if (found != null) {
                        return found;
                    }
                } catch (Throwable ignored) {
                    // continue searching
                }
            }
        }
        return null;
    }

    private static boolean isNetworkTraversalCandidate(String className) {
        return className.contains("network")
            || className.contains("Connection")
            || className.contains("PacketListener")
            || className.contains("PlayerConnection")
            || className.contains("NetworkManager");
    }

    private static String describeViaProtocol(UUID uuid) {
        try {
            Class<?> viaCls = Class.forName("com.viaversion.viaversion.api.Via");
            Object api = viaCls.getMethod("getAPI").invoke(null);
            Object verObj = api.getClass().getMethod("getPlayerVersion", UUID.class).invoke(api, uuid);
            if (verObj instanceof Integer proto && proto > 0) {
                return "via_proto=" + proto;
            }
        } catch (Throwable ignored) {
            // ViaVersion not installed or unavailable
        }
        return "native";
    }

    void logRescue(String playerName, UUID uuid, String cause, int rawLen, String hexPreview, boolean dropped) {
        int count = rescueCounts.computeIfAbsent(uuid, k -> new AtomicInteger(0)).incrementAndGet();
        if (count <= 3 || count % 50 == 0) {
            String action = dropped
                ? "dropped irreparably truncated packet to prevent disconnect"
                : "rewrote to safe server-authoritative click (stateId=-1, clean resync)";
            getLogger().info(
                "[ClickGuard] Rescued malformed container_click #" + count
                    + " from " + playerName + " (" + describeViaProtocol(uuid) + ")"
                    + " | cause=" + cause
                    + " | rawLen=" + rawLen
                    + " | hex=" + hexPreview
                    + " -> " + action
            );
        }
    }

    private static final class DecoderInspection {
        final ChannelHandler decoderRef;
        final boolean isPlay;
        final int containerClickPacketId;
        final Object codec;
        final Method decodeMethod;

        DecoderInspection(ChannelHandler decoderRef, boolean isPlay, int containerClickPacketId, Object codec, Method decodeMethod) {
            this.decoderRef = decoderRef;
            this.isPlay = isPlay;
            this.containerClickPacketId = containerClickPacketId;
            this.codec = codec;
            this.decodeMethod = decodeMethod;
        }

        void trialDecode(ByteBuf probe) throws Throwable {
            try {
                decodeMethod.invoke(codec, probe);
            } catch (java.lang.reflect.InvocationTargetException ite) {
                throw ite.getCause() != null ? ite.getCause() : ite;
            }
        }
    }

    private static final class ClickGuardHandler extends ChannelInboundHandlerAdapter {
        private final AetherCoreClickGuardPlugin plugin;
        private final String playerName;
        private final UUID playerUuid;
        private volatile DecoderInspection cachedInspection;

        ClickGuardHandler(AetherCoreClickGuardPlugin plugin, String playerName, UUID playerUuid) {
            this.plugin = plugin;
            this.playerName = playerName;
            this.playerUuid = playerUuid;
        }

        @Override
        public void channelRead(ChannelHandlerContext ctx, Object msg) throws Exception {
            if (!(msg instanceof ByteBuf buf) || !buf.isReadable()) {
                ctx.fireChannelRead(msg);
                return;
            }

            ChannelHandler decoder = ctx.pipeline().get(DECODER_NAME);
            if (decoder == null) {
                ctx.fireChannelRead(msg);
                return;
            }

            DecoderInspection info = getOrInspectDecoder(decoder);
            if (!info.isPlay || info.containerClickPacketId < 0 || info.codec == null || info.decodeMethod == null) {
                ctx.fireChannelRead(msg);
                return;
            }

            // Ultra-fast peek: skip all packets except serverbound/minecraft:container_click
            int startIndex = buf.readerIndex();
            int packetId = peekVarInt(buf);
            if (packetId != info.containerClickPacketId) {
                ctx.fireChannelRead(msg);
                return;
            }

            // Zero-copy trial decode against Paper's exact PLAY codec
            ByteBuf probe = buf.slice(startIndex, buf.readableBytes());
            Throwable failure = null;
            int trailingBytes = 0;
            try {
                info.trialDecode(probe);
                trailingBytes = probe.readableBytes();
            } catch (Throwable t) {
                failure = t;
            }

            if (failure == null && trailingBytes == 0) {
                // Packet is 100% valid — forward original buffer completely untouched
                ctx.fireChannelRead(msg);
                return;
            }

            // Packet WOULD have crashed Paper's PacketDecoder! Rescue it cleanly.
            int rawLen = buf.readableBytes();
            String hexPreview = toHexPreview(buf, startIndex, Math.min(rawLen, 48));
            String causeSummary = failure != null
                ? summarizeRootCause(failure)
                : ("trailing_bytes=" + trailingBytes);

            ByteBuf sanitized = buildSanitizedClick(ctx, buf, startIndex, info.containerClickPacketId, info);
            if (sanitized != null) {
                plugin.logRescue(playerName, playerUuid, causeSummary, rawLen, hexPreview, false);
                buf.release();
                ctx.fireChannelRead(sanitized);
                return;
            }

            // Header itself was irreparably truncated — drop safely instead of kicking the player
            plugin.logRescue(playerName, playerUuid, causeSummary, rawLen, hexPreview, true);
            buf.release();
        }

        private DecoderInspection getOrInspectDecoder(ChannelHandler decoder) {
            DecoderInspection current = this.cachedInspection;
            if (current != null && current.decoderRef == decoder) {
                return current;
            }
            DecoderInspection fresh = inspectDecoder(decoder);
            this.cachedInspection = fresh;
            return fresh;
        }

        private static DecoderInspection inspectDecoder(ChannelHandler decoder) {
            try {
                Object protocolInfo = findProtocolInfo(decoder);
                if (protocolInfo == null) {
                    return new DecoderInspection(decoder, false, -1, null, null);
                }

                // Check if protocol is PLAY
                boolean isPlay = false;
                for (Method m : protocolInfo.getClass().getMethods()) {
                    if (m.getParameterCount() == 0 && (m.getName().equals("id") || m.getReturnType().getSimpleName().equals("ConnectionProtocol"))) {
                        try {
                            m.setAccessible(true);
                            Object protoEnum = m.invoke(protocolInfo);
                            if (protoEnum != null) {
                                String s = protoEnum.toString();
                                if ("PLAY".equalsIgnoreCase(s)) {
                                    isPlay = true;
                                    break;
                                }
                                // Also check ConnectionProtocol.id() -> "play"
                                try {
                                    Method idM = protoEnum.getClass().getMethod("id");
                                    Object idStr = idM.invoke(protoEnum);
                                    if ("play".equalsIgnoreCase(String.valueOf(idStr))) {
                                        isPlay = true;
                                        break;
                                    }
                                } catch (Throwable ignored) {
                                }
                            }
                        } catch (Throwable ignored) {
                        }
                    }
                }
                if (!isPlay) {
                    return new DecoderInspection(decoder, false, -1, null, null);
                }

                // Extract StreamCodec<ByteBuf, Packet>
                Object codec = findCodec(protocolInfo);
                if (codec == null) {
                    return new DecoderInspection(decoder, true, -1, null, null);
                }

                Method decodeMethod = findDecodeMethod(codec);
                int clickId = findContainerClickPacketId(codec, 0, Collections.newSetFromMap(new IdentityHashMap<>()));
                return new DecoderInspection(decoder, true, clickId, codec, decodeMethod);
            } catch (Throwable t) {
                return new DecoderInspection(decoder, false, -1, null, null);
            }
        }

        private static Object findProtocolInfo(ChannelHandler decoder) {
            for (Class<?> c = decoder.getClass(); c != null && c != Object.class; c = c.getSuperclass()) {
                for (Field f : c.getDeclaredFields()) {
                    if (Modifier.isStatic(f.getModifiers())) {
                        continue;
                    }
                    String tn = f.getType().getName();
                    if (tn.contains("ProtocolInfo") || hasMethod(f.getType(), "codec")) {
                        try {
                            f.setAccessible(true);
                            Object val = f.get(decoder);
                            if (val != null) {
                                return val;
                            }
                        } catch (Throwable ignored) {
                        }
                    }
                }
            }
            return null;
        }

        private static Object findCodec(Object protocolInfo) {
            try {
                Method m = protocolInfo.getClass().getMethod("codec");
                m.setAccessible(true);
                return m.invoke(protocolInfo);
            } catch (Throwable ignored) {
            }
            for (Method m : protocolInfo.getClass().getMethods()) {
                if (m.getParameterCount() == 0 && m.getReturnType().getName().contains("StreamCodec")) {
                    try {
                        m.setAccessible(true);
                        return m.invoke(protocolInfo);
                    } catch (Throwable ignored) {
                    }
                }
            }
            return null;
        }

        private static Method findDecodeMethod(Object codec) {
            // Prefer decode(Object) or decode(ByteBuf)
            for (Method m : codec.getClass().getMethods()) {
                if (m.getName().equals("decode") && m.getParameterCount() == 1) {
                    Class<?> p = m.getParameterTypes()[0];
                    if (p == ByteBuf.class || p == Object.class) {
                        m.setAccessible(true);
                        return m;
                    }
                }
            }
            return null;
        }

        private static int findContainerClickPacketId(Object obj, int depth, Set<Object> visited) {
            if (obj == null || depth > 3 || !visited.add(obj)) {
                return -1;
            }
            for (Class<?> c = obj.getClass(); c != null && c != Object.class; c = c.getSuperclass()) {
                for (Field f : c.getDeclaredFields()) {
                    if (Modifier.isStatic(f.getModifiers())) {
                        continue;
                    }
                    try {
                        f.setAccessible(true);
                        Object val = f.get(obj);
                        if (val instanceof List<?> list && !list.isEmpty()) {
                            for (int i = 0; i < list.size(); i++) {
                                Object entry = list.get(i);
                                if (entry == null) {
                                    continue;
                                }
                                String entryStr = inspectEntryTypeString(entry);
                                if (entryStr != null && entryStr.contains("container_click")) {
                                    return i;
                                }
                            }
                        } else if (val != null && val.getClass().getName().contains("network.codec")) {
                            int nested = findContainerClickPacketId(val, depth + 1, visited);
                            if (nested >= 0) {
                                return nested;
                            }
                        }
                    } catch (Throwable ignored) {
                    }
                }
            }
            return -1;
        }

        private static String inspectEntryTypeString(Object entry) {
            try {
                Method tm = entry.getClass().getMethod("type");
                tm.setAccessible(true);
                Object t = tm.invoke(entry);
                if (t != null) {
                    return t.toString();
                }
            } catch (Throwable ignored) {
            }
            for (Field f : entry.getClass().getDeclaredFields()) {
                if (Modifier.isStatic(f.getModifiers())) {
                    continue;
                }
                if (f.getName().equals("type") || f.getType().getName().contains("PacketType")) {
                    try {
                        f.setAccessible(true);
                        Object t = f.get(entry);
                        if (t != null) {
                            return t.toString();
                        }
                    } catch (Throwable ignored) {
                    }
                }
            }
            return entry.toString();
        }

        private static boolean hasMethod(Class<?> cls, String name) {
            for (Method m : cls.getMethods()) {
                if (m.getName().equals(name) && m.getParameterCount() == 0) {
                    return true;
                }
            }
            return false;
        }

        /**
         * Parses ONLY the universal 5-field header of {@code ServerboundContainerClickPacket}
         * ({@code containerId}, {@code stateId}, {@code slotNum}, {@code buttonNum},
         * {@code containerInput}) and builds a spec-valid replacement packet with
         * {@code stateId = -1}, empty {@code changedSlots}, and empty {@code carriedItem}.
         * Self-verifies against the server's own {@code ProtocolInfo.codec()} before returning.
         */
        private static ByteBuf buildSanitizedClick(
            ChannelHandlerContext ctx,
            ByteBuf original,
            int startIndex,
            int packetId,
            DecoderInspection info
        ) {
            // Try modern VarInt containerId first (1.21.2 - 26.4+), then fallback to Byte containerId (1.17.1 - 1.21.1)
            ByteBuf modern = tryBuildSanitized(ctx, original, startIndex, packetId, true, info);
            if (modern != null) {
                return modern;
            }
            return tryBuildSanitized(ctx, original, startIndex, packetId, false, info);
        }

        private static ByteBuf tryBuildSanitized(
            ChannelHandlerContext ctx,
            ByteBuf original,
            int startIndex,
            int packetId,
            boolean varIntContainerId,
            DecoderInspection info
        ) {
            ByteBuf view = original.slice(startIndex, original.readableBytes());
            try {
                int readPid = readVarIntStrict(view);
                if (readPid != packetId) {
                    return null;
                }
                int containerId = varIntContainerId ? readVarIntStrict(view) : (view.readByte() & 0xFF);
                // Consume client's stateId (we replace it with -1 for clean authoritative resync)
                readVarIntStrict(view);
                if (view.readableBytes() < 4) { // 2 (short slot) + 1 (byte btn) + >=1 (varint input)
                    return null;
                }
                short slotNum = view.readShort();
                byte buttonNum = view.readByte();
                int containerInput = readVarIntStrict(view);
                if (containerInput < 0 || containerInput > 6) {
                    containerInput = 0; // Safe fallback to PICKUP
                }

                ByteBuf out = ctx.alloc().buffer(24);
                try {
                    writeVarInt(out, packetId);
                    if (varIntContainerId) {
                        writeVarInt(out, containerId);
                    } else {
                        out.writeByte(containerId & 0xFF);
                    }
                    writeVarInt(out, -1); // stateId = -1 -> forces Paper to send full clean resync
                    out.writeShort(slotNum);
                    out.writeByte(buttonNum);
                    writeVarInt(out, containerInput);
                    writeVarInt(out, 0);  // changedSlots count = 0
                    out.writeByte(0);     // carriedItem = EMPTY (valid for HashedStack, 1.20.5 ItemStack, and 1.17-1.20.4 ItemStack!)

                    // Self-verify against the server's OWN codec before releasing!
                    ByteBuf verify = out.slice();
                    info.trialDecode(verify);
                    if (verify.readableBytes() == 0) {
                        return out;
                    }
                    out.release();
                    return null;
                } catch (Throwable t) {
                    out.release();
                    return null;
                }
            } catch (Throwable t) {
                return null;
            }
        }

        private static int peekVarInt(ByteBuf buf) {
            int idx = buf.readerIndex();
            int limit = buf.writerIndex();
            int result = 0;
            int shift = 0;
            while (idx < limit) {
                byte b = buf.getByte(idx++);
                result |= (b & 0x7F) << shift;
                if ((b & 0x80) == 0) {
                    return result;
                }
                shift += 7;
                if (shift > 35) {
                    return -1;
                }
            }
            return -1;
        }

        private static int readVarIntStrict(ByteBuf buf) {
            int result = 0;
            int shift = 0;
            while (true) {
                if (!buf.isReadable()) {
                    throw new IndexOutOfBoundsException("Truncated VarInt");
                }
                byte b = buf.readByte();
                result |= (b & 0x7F) << shift;
                if ((b & 0x80) == 0) {
                    return result;
                }
                shift += 7;
                if (shift >= 35) {
                    throw new IllegalArgumentException("VarInt too big");
                }
            }
        }

        private static void writeVarInt(ByteBuf buf, int value) {
            int v = value;
            while ((v & ~0x7F) != 0) {
                buf.writeByte((v & 0x7F) | 0x80);
                v >>>= 7;
            }
            buf.writeByte(v);
        }

        private static String summarizeRootCause(Throwable t) {
            Throwable cur = t;
            int guard = 0;
            while (cur.getCause() != null && cur.getCause() != cur && guard++ < 8) {
                cur = cur.getCause();
            }
            String msg = cur.getMessage();
            return cur.getClass().getSimpleName() + (msg != null ? ": " + msg : "");
        }

        private static String toHexPreview(ByteBuf buf, int startIndex, int len) {
            StringBuilder sb = new StringBuilder(len * 2);
            for (int i = 0; i < len; i++) {
                int v = buf.getUnsignedByte(startIndex + i);
                if (v < 16) {
                    sb.append('0');
                }
                sb.append(Integer.toHexString(v));
            }
            return sb.toString();
        }
    }
}
