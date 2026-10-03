//! The pre-game login sequence packets (protocol 766):
//! RequestNetworkSettings → NetworkSettings → Login → [handshake] →
//! PlayStatus → ResourcePacksInfo/Stack/Response, plus Disconnect.

use std::io::{Read, Write};

use uuid::Uuid;

use super::GamePacket;
use crate::codec::{self, CodecError};

/// First client packet: asks which compression the server will use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestNetworkSettings {
    /// Client's protocol version (big-endian legacy field).
    pub client_protocol: i32,
}

impl GamePacket for RequestNetworkSettings {
    const ID: u32 = 193;

    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_i32_be(w, self.client_protocol)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        Ok(Self {
            client_protocol: codec::read_i32_be(r)?,
        })
    }
}

/// Server reply enabling compression for everything that follows.
#[derive(Debug, Clone, PartialEq)]
pub struct NetworkSettings {
    /// Streams shorter than this stay uncompressed.
    pub compression_threshold: u16,
    /// 0 = zlib, 1 = snappy, 0xFFFF = none.
    pub compression_algorithm: u16,
    /// Ask the client to throttle rendering of distant players.
    pub client_throttle: bool,
    /// Player-count threshold for throttling.
    pub client_throttle_threshold: u8,
    /// Throttle scalar.
    pub client_throttle_scalar: f32,
}

impl GamePacket for NetworkSettings {
    const ID: u32 = 143;

    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_u16_le(w, self.compression_threshold)?;
        codec::write_u16_le(w, self.compression_algorithm)?;
        codec::write_bool(w, self.client_throttle)?;
        codec::write_u8(w, self.client_throttle_threshold)?;
        codec::write_f32_le(w, self.client_throttle_scalar)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        Ok(Self {
            compression_threshold: codec::read_u16_le(r)?,
            compression_algorithm: codec::read_u16_le(r)?,
            client_throttle: codec::read_bool(r)?,
            client_throttle_threshold: codec::read_u8(r)?,
            client_throttle_scalar: codec::read_f32_le(r)?,
        })
    }
}

/// The login request: protocol version plus the two JWT blobs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Login {
    /// Protocol version (big-endian legacy field).
    pub protocol: i32,
    /// Identity blob: JSON `{"chain": [jwt, ...]}`.
    pub identity: String,
    /// Client-data JWT (skin, device, locale...), signed by the identity key.
    pub client: String,
}

impl GamePacket for Login {
    const ID: u32 = 1;

    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_i32_be(w, self.protocol)?;
        let mut tokens = Vec::with_capacity(self.identity.len() + self.client.len() + 8);
        codec::write_little_string(&mut tokens, &self.identity)?;
        codec::write_little_string(&mut tokens, &self.client)?;
        codec::write_var_u32(w, tokens.len() as u32)?;
        Ok(w.write_all(&tokens)?)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        let protocol = codec::read_i32_be(r)?;
        let tokens = codec::read_byte_array(r, "login tokens")?;
        let mut cursor = std::io::Cursor::new(tokens.as_slice());
        let identity = codec::read_little_string(&mut cursor)?;
        let client = codec::read_little_string(&mut cursor)?;
        Ok(Self {
            protocol,
            identity,
            client,
        })
    }
}

/// Login/spawn progression status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum PlayStatus {
    /// Login accepted; proceed with resource packs.
    LoginSuccess = 0,
    /// Client protocol older than the server's.
    FailedClientOutdated = 1,
    /// Client protocol newer than the server's.
    FailedServerOutdated = 2,
    /// Sent right before the player spawns.
    PlayerSpawn = 3,
    /// Invalid tenant (EDU).
    FailedInvalidTenant = 4,
    /// EDU/vanilla mismatch.
    FailedVanillaEdu = 5,
    /// Vanilla/EDU mismatch.
    FailedEduVanilla = 6,
    /// Server is full.
    FailedServerFull = 7,
    /// Editor/vanilla mismatch.
    FailedEditorVanilla = 8,
    /// Vanilla/editor mismatch.
    FailedVanillaEditor = 9,
}

impl GamePacket for PlayStatus {
    const ID: u32 = 2;

    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_i32_be(w, *self as i32)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        let raw = codec::read_i32_be(r)?;
        Ok(match raw {
            0 => Self::LoginSuccess,
            1 => Self::FailedClientOutdated,
            2 => Self::FailedServerOutdated,
            3 => Self::PlayerSpawn,
            4 => Self::FailedInvalidTenant,
            5 => Self::FailedVanillaEdu,
            6 => Self::FailedEduVanilla,
            7 => Self::FailedServerFull,
            8 => Self::FailedEditorVanilla,
            9 => Self::FailedVanillaEditor,
            other => {
                return Err(CodecError::UnknownDiscriminant {
                    what: "play status",
                    value: i64::from(other),
                });
            }
        })
    }
}

/// Starts encryption: carries the server's handshake JWT (key + salt).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerToClientHandshake {
    /// ES384 JWT signed with the server key; `salt` claim carries the nonce.
    pub token: String,
}

impl GamePacket for ServerToClientHandshake {
    const ID: u32 = 3;

    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_string(w, &self.token)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        Ok(Self {
            token: codec::read_string(r)?,
        })
    }
}

/// Client acknowledgment that encryption is active (already encrypted).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientToServerHandshake;

impl GamePacket for ClientToServerHandshake {
    const ID: u32 = 4;

    fn encode_body<W: Write>(&self, _w: &mut W) -> Result<(), CodecError> {
        Ok(())
    }

    fn decode_body<R: Read>(_r: &mut R) -> Result<Self, CodecError> {
        Ok(Self)
    }
}

/// Kicks the client with a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disconnect {
    /// Telemetry reason code (0 = unknown).
    pub reason: i32,
    /// Message shown to the player; `None` hides the disconnect screen text.
    pub message: Option<DisconnectMessage>,
}

/// The visible part of a disconnect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisconnectMessage {
    /// Message shown on the disconnect screen.
    pub message: String,
    /// Profanity-filtered variant.
    pub filtered_message: String,
}

impl GamePacket for Disconnect {
    const ID: u32 = 5;

    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_var_i32(w, self.reason)?;
        codec::write_bool(w, self.message.is_none())?;
        if let Some(m) = &self.message {
            codec::write_string(w, &m.message)?;
            codec::write_string(w, &m.filtered_message)?;
        }
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        let reason = codec::read_var_i32(r)?;
        let hide = codec::read_bool(r)?;
        let message = if hide {
            None
        } else {
            Some(DisconnectMessage {
                message: codec::read_string(r)?,
                filtered_message: codec::read_string(r)?,
            })
        };
        Ok(Self { reason, message })
    }
}

/// One downloadable texture pack entry.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TexturePackInfo {
    /// Pack UUID.
    pub uuid: Uuid,
    /// Pack version string.
    pub version: String,
    /// Download size in bytes.
    pub size: u64,
    /// Decryption key for encrypted packs; empty otherwise.
    pub content_key: String,
    /// Selected sub-pack.
    pub sub_pack_name: String,
    /// Content identity for encrypted packs.
    pub content_identity: String,
    /// Pack ships scripts.
    pub has_scripts: bool,
    /// Pack is an addon.
    pub addon_pack: bool,
    /// Pack uses ray tracing.
    pub rtx_enabled: bool,
    /// CDN download URL; empty = download via pack chunks.
    pub cdn_url: String,
}

/// Advertises the server's resource packs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResourcePacksInfo {
    /// Client must accept the packs to join.
    pub must_accept: bool,
    /// Any pack is an addon.
    pub has_addons: bool,
    /// Any pack uses scripts.
    pub has_scripts: bool,
    /// World-template pack UUID (nil when none).
    pub world_template_uuid: Uuid,
    /// World-template version (empty when none).
    pub world_template_version: String,
    /// Texture packs offered for download.
    pub texture_packs: Vec<TexturePackInfo>,
}

impl GamePacket for ResourcePacksInfo {
    const ID: u32 = 6;

    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_bool(w, self.must_accept)?;
        codec::write_bool(w, self.has_addons)?;
        codec::write_bool(w, self.has_scripts)?;
        codec::write_uuid(w, &self.world_template_uuid)?;
        codec::write_string(w, &self.world_template_version)?;
        codec::write_i16_le(w, self.texture_packs.len() as i16)?;
        for pack in &self.texture_packs {
            codec::write_uuid(w, &pack.uuid)?;
            codec::write_string(w, &pack.version)?;
            codec::write_u64_le(w, pack.size)?;
            codec::write_string(w, &pack.content_key)?;
            codec::write_string(w, &pack.sub_pack_name)?;
            codec::write_string(w, &pack.content_identity)?;
            codec::write_bool(w, pack.has_scripts)?;
            codec::write_bool(w, pack.addon_pack)?;
            codec::write_bool(w, pack.rtx_enabled)?;
            codec::write_string(w, &pack.cdn_url)?;
        }
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        let must_accept = codec::read_bool(r)?;
        let has_addons = codec::read_bool(r)?;
        let has_scripts = codec::read_bool(r)?;
        let world_template_uuid = codec::read_uuid(r)?;
        let world_template_version = codec::read_string(r)?;
        let count = codec::read_i16_le(r)?.max(0) as usize;
        let mut texture_packs = Vec::with_capacity(count.min(64));
        for _ in 0..count {
            texture_packs.push(TexturePackInfo {
                uuid: codec::read_uuid(r)?,
                version: codec::read_string(r)?,
                size: codec::read_u64_le(r)?,
                content_key: codec::read_string(r)?,
                sub_pack_name: codec::read_string(r)?,
                content_identity: codec::read_string(r)?,
                has_scripts: codec::read_bool(r)?,
                addon_pack: codec::read_bool(r)?,
                rtx_enabled: codec::read_bool(r)?,
                cdn_url: codec::read_string(r)?,
            });
        }
        Ok(Self {
            must_accept,
            has_addons,
            has_scripts,
            world_template_uuid,
            world_template_version,
            texture_packs,
        })
    }
}

/// A pack reference in the applied stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackIdVersion {
    /// Pack UUID as a string.
    pub uuid: String,
    /// Pack version.
    pub version: String,
    /// Subpack/module name.
    pub name: String,
}

/// A gameplay experiment toggle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Experiment {
    /// Experiment identifier.
    pub name: String,
    /// Whether it is enabled.
    pub enabled: bool,
}

/// The final order packs apply in.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResourcePackStack {
    /// Client must accept to join.
    pub must_accept: bool,
    /// Behavior pack stack, bottom first.
    pub behavior_packs: Vec<PackIdVersion>,
    /// Resource pack stack, bottom first.
    pub resource_packs: Vec<PackIdVersion>,
    /// Game version the packs target.
    pub game_version: String,
    /// Experiments state.
    pub experiments: Vec<Experiment>,
    /// Experiments were enabled on this world before.
    pub experiments_previously_used: bool,
    /// Editor packs present.
    pub has_editor_packs: bool,
}

fn write_pack_list<W: Write>(w: &mut W, packs: &[PackIdVersion]) -> Result<(), CodecError> {
    codec::write_var_u32(w, packs.len() as u32)?;
    for pack in packs {
        codec::write_string(w, &pack.uuid)?;
        codec::write_string(w, &pack.version)?;
        codec::write_string(w, &pack.name)?;
    }
    Ok(())
}

fn read_pack_list<R: Read>(r: &mut R) -> Result<Vec<PackIdVersion>, CodecError> {
    let count = codec::read_var_u32(r)? as usize;
    if count > 4096 {
        return Err(CodecError::LengthCap {
            what: "pack stack",
            got: count,
            cap: 4096,
        });
    }
    let mut packs = Vec::with_capacity(count.min(64));
    for _ in 0..count {
        packs.push(PackIdVersion {
            uuid: codec::read_string(r)?,
            version: codec::read_string(r)?,
            name: codec::read_string(r)?,
        });
    }
    Ok(packs)
}

impl GamePacket for ResourcePackStack {
    const ID: u32 = 7;

    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_bool(w, self.must_accept)?;
        write_pack_list(w, &self.behavior_packs)?;
        write_pack_list(w, &self.resource_packs)?;
        codec::write_string(w, &self.game_version)?;
        codec::write_i32_le(w, self.experiments.len() as i32)?;
        for experiment in &self.experiments {
            codec::write_string(w, &experiment.name)?;
            codec::write_bool(w, experiment.enabled)?;
        }
        codec::write_bool(w, self.experiments_previously_used)?;
        codec::write_bool(w, self.has_editor_packs)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        let must_accept = codec::read_bool(r)?;
        let behavior_packs = read_pack_list(r)?;
        let resource_packs = read_pack_list(r)?;
        let game_version = codec::read_string(r)?;
        let experiment_count = codec::read_i32_le(r)?.max(0) as usize;
        if experiment_count > 1024 {
            return Err(CodecError::LengthCap {
                what: "experiments",
                got: experiment_count,
                cap: 1024,
            });
        }
        let mut experiments = Vec::with_capacity(experiment_count.min(64));
        for _ in 0..experiment_count {
            experiments.push(Experiment {
                name: codec::read_string(r)?,
                enabled: codec::read_bool(r)?,
            });
        }
        Ok(Self {
            must_accept,
            behavior_packs,
            resource_packs,
            game_version,
            experiments,
            experiments_previously_used: codec::read_bool(r)?,
            has_editor_packs: codec::read_bool(r)?,
        })
    }
}

/// The client's answer to [`ResourcePacksInfo`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourcePackClientResponse {
    /// 1 = refused, 2 = send packs, 3 = have all packs, 4 = completed.
    pub status: PackResponseStatus,
    /// Packs the client wants downloaded (status 2).
    pub pack_ids: Vec<String>,
}

/// Client pack-negotiation status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PackResponseStatus {
    /// No response.
    None = 0,
    /// Player refused the packs.
    Refused = 1,
    /// Player requests the listed packs.
    SendPacks = 2,
    /// Player has every pack already.
    HaveAllPacks = 3,
    /// Negotiation complete.
    Completed = 4,
}

impl GamePacket for ResourcePackClientResponse {
    const ID: u32 = 8;

    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_u8(w, self.status as u8)?;
        codec::write_i16_le(w, self.pack_ids.len() as i16)?;
        for id in &self.pack_ids {
            codec::write_string(w, id)?;
        }
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        let status = match codec::read_u8(r)? {
            0 => PackResponseStatus::None,
            1 => PackResponseStatus::Refused,
            2 => PackResponseStatus::SendPacks,
            3 => PackResponseStatus::HaveAllPacks,
            4 => PackResponseStatus::Completed,
            other => {
                return Err(CodecError::UnknownDiscriminant {
                    what: "pack response status",
                    value: i64::from(other),
                });
            }
        };
        let count = codec::read_i16_le(r)?.max(0) as usize;
        if count > 4096 {
            return Err(CodecError::LengthCap {
                what: "pack ids",
                got: count,
                cap: 4096,
            });
        }
        let mut pack_ids = Vec::with_capacity(count.min(64));
        for _ in 0..count {
            pack_ids.push(codec::read_string(r)?);
        }
        Ok(Self { status, pack_ids })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packets::{PacketHeader, encode};
    use std::io::Cursor;

    fn roundtrip<P: GamePacket + PartialEq + std::fmt::Debug>(packet: &P) {
        let wire = encode(packet);
        let mut cursor = Cursor::new(wire.as_slice());
        let header = PacketHeader::decode(&mut cursor).unwrap();
        assert_eq!(header.id, P::ID);
        let decoded = P::decode_body(&mut cursor).unwrap();
        assert_eq!(&decoded, packet);
        assert_eq!(cursor.position() as usize, wire.len(), "no trailing bytes");
    }

    #[test]
    fn login_flow_packets_roundtrip() {
        roundtrip(&RequestNetworkSettings {
            client_protocol: 766,
        });
        roundtrip(&NetworkSettings {
            compression_threshold: 256,
            compression_algorithm: 1,
            client_throttle: false,
            client_throttle_threshold: 0,
            client_throttle_scalar: 0.0,
        });
        roundtrip(&Login {
            protocol: 766,
            identity: r#"{"chain":["a.b.c"]}"#.into(),
            client: "x.y.z".into(),
        });
        roundtrip(&PlayStatus::LoginSuccess);
        roundtrip(&ServerToClientHandshake {
            token: "h.p.s".into(),
        });
        roundtrip(&ClientToServerHandshake);
        roundtrip(&Disconnect {
            reason: 0,
            message: Some(DisconnectMessage {
                message: "closed".into(),
                filtered_message: String::new(),
            }),
        });
        roundtrip(&Disconnect {
            reason: 5,
            message: None,
        });
        roundtrip(&ResourcePacksInfo::default());
        roundtrip(&ResourcePacksInfo {
            must_accept: true,
            texture_packs: vec![TexturePackInfo {
                uuid: uuid::Uuid::from_u128(0x1234_5678_9abc_def0_1234_5678_9abc_def0),
                version: "1.0.0".into(),
                size: 1024,
                ..TexturePackInfo::default()
            }],
            ..ResourcePacksInfo::default()
        });
        roundtrip(&ResourcePackStack {
            game_version: "1.21.50".into(),
            experiments: vec![Experiment {
                name: "cameras".into(),
                enabled: true,
            }],
            ..ResourcePackStack::default()
        });
        roundtrip(&ResourcePackClientResponse {
            status: PackResponseStatus::HaveAllPacks,
            pack_ids: vec!["uuid_version".into()],
        });
    }

    #[test]
    fn unknown_play_status_is_rejected() {
        let mut buf = Vec::new();
        crate::codec::write_i32_be(&mut buf, 99).unwrap();
        assert!(PlayStatus::decode_body(&mut Cursor::new(buf.as_slice())).is_err());
    }
}
