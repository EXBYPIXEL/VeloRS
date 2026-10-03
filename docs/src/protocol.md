# Protocol Notes

Velors targets Minecraft Bedrock **1.21.50**: network protocol **766**, RakNet
protocol **11**, game version string `1.21.50`. All version constants live in
`velors-protocol/src/version.rs` so a protocol bump touches one file.

## Transport (RakNet 11)

Offline handshake (unconnected ping/pong with the MOTD, open-connection
request/reply 1 & 2 with the cookie), then a connected session with ACK/NAK
(inclusive ranges), reliability and ordering channels (u24 LE indices), split
packets, MTU discovery, and congestion control (Karn's rule; retransmits use
fresh sequence numbers). See `velors-raknet`.

## Game layer

- **Batching:** game packets are wrapped in the `0xFE` batch, each packet
  varuint-length-prefixed; the header varuint is `(id & 0x3FF) | subclient bits`.
- **Compression:** a method-id byte selects zlib-raw (`0x00`), snappy (`0x01`),
  or none (`0xFF`), negotiated in `NetworkSettings`.
- **Encryption:** ECDH P-384 → AES-256-CTR with a per-packet SHA-256 trailer;
  key = SHA256(salt ‖ shared secret), IV = key[..12] + counter.
- **Login:** a JWT chain (`{"chain":[…]}`, ES384) verified for x5u continuity
  against the Mojang root key, with a pluggable trust anchor for proxies/tests.

## Proxy (WaterdogPE)

With `[network.proxy] enabled`, sessions from a trusted proxy IP skip Xbox auth
and downstream encryption (the proxy validated them upstream), matching
WaterdogPE's downstream behavior. `trusted-proxies` gates identity forwarding.

## World format

Bedrock LevelDB with the Mojang zlib-raw compressor (id 4). Chunk records are
keyed by LE chunk X/Z (+ dimension for non-overworld) and a tag byte; subchunks
use format v9 with LittleEndian-NBT block palettes. `level.dat` is an 8-byte
header + one little-endian NBT compound. See `velors-world`.

## Reference priority

When references disagree, Velors prefers observed **BDS** behavior → **Mojang
docs** → **pmmp** → **Cloudburst** → **Dragonfly**, and records the decision in
a code comment. Packet fields and game constants are always traced to a
reference, never invented.
