# Bundled Plugin: `AetherCoreClickGuard`

## 1. Purpose
Lightweight, zero-dependency Java 17 Paper/Purpur/Folia/Spigot plugin (`AetherCoreClickGuard.jar`) embedded in AetherCore and auto-deployed into `plugins/` before server startup to prevent `DecoderException: Failed to decode packet 'serverbound/minecraft:container_click'` disconnects during crafting or inventory interactions.

## 2. How It Works
- Attaches a Netty `ChannelInboundHandlerAdapter` (`aethercore-click-guard`) immediately before the server's vanilla `decoder` (`PacketDecoder`) — after `decompress` and `via-decoder`.
- Dynamically inspects `PacketDecoder.protocolInfo` to identify `PLAY` state and locate the exact `serverbound/minecraft:container_click` packet ID at runtime (works across MC 1.19–26.4.1+ without hardcoded IDs or NMS version coupling).
- For every `container_click` packet, performs a zero-copy trial decode against `protocolInfo.codec()`:
  - **Valid packets:** Forwarded untouched with zero overhead.
  - **Malformed packets** (out-of-range item/component ID, truncated `HashedStack`, trailing bytes, cross-version/third-party Rust or modded client mismatch): Preserves the exact `(containerId, slotNum, buttonNum, containerInput)` click header, sets `stateId = -1`, empties `changedSlots` and `carriedItem`, self-verifies the rewritten buffer against the server's own codec, and forwards it so the server executes the click authoritatively and sends a clean inventory/crafting resync.
- Logs a rate-limited diagnostic summary (client ViaVersion protocol, root exception cause, raw hex preview) on rescue.

## 3. Rebuild Instructions
Requires JDK 17+ (`javac`, `jar`), a Java-17-compiled Paper/Spigot API jar, and Netty + Kyori Adventure jars:
```bash
./build.sh /path/to/paper-api-with-netty.jar
```
