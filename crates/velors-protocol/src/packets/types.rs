//! Small shared field types used across gameplay packets.

use std::io::{Read, Write};

use crate::codec::{self, CodecError};

/// A 3-component float vector (position, velocity).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3f {
    /// X component.
    pub x: f32,
    /// Y component.
    pub y: f32,
    /// Z component.
    pub z: f32,
}

impl Vec3f {
    /// Encodes the three little-endian floats.
    pub fn encode<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_f32_le(w, self.x)?;
        codec::write_f32_le(w, self.y)?;
        codec::write_f32_le(w, self.z)
    }

    /// Decodes the three little-endian floats.
    pub fn decode<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        Ok(Self {
            x: codec::read_f32_le(r)?,
            y: codec::read_f32_le(r)?,
            z: codec::read_f32_le(r)?,
        })
    }
}

/// A 2-component float vector (yaw/pitch rotation).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec2f {
    /// First component (yaw or x).
    pub x: f32,
    /// Second component (pitch or z).
    pub z: f32,
}

impl Vec2f {
    /// Encodes the two little-endian floats.
    pub fn encode<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_f32_le(w, self.x)?;
        codec::write_f32_le(w, self.z)
    }

    /// Decodes the two little-endian floats.
    pub fn decode<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        Ok(Self {
            x: codec::read_f32_le(r)?,
            z: codec::read_f32_le(r)?,
        })
    }
}

/// A block position: `x`/`z` ZigZag VarInt, `y` unsigned VarInt carrying the
/// raw two's-complement bits (pmmp `putBlockPosition`: "Y coordinate may be
/// signed, but it's written unsigned").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockPos {
    /// Block X.
    pub x: i32,
    /// Block Y.
    pub y: i32,
    /// Block Z.
    pub z: i32,
}

impl BlockPos {
    /// Encodes the block position.
    pub fn encode<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_var_i32(w, self.x)?;
        codec::write_var_u32(w, self.y as u32)?;
        codec::write_var_i32(w, self.z)
    }

    /// Decodes the block position.
    pub fn decode<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        Ok(Self {
            x: codec::read_var_i32(r)?,
            y: codec::read_var_u32(r)? as i32,
            z: codec::read_var_i32(r)?,
        })
    }
}

/// A block position with all three coordinates as ZigZag VarInts (pmmp
/// `putSignedBlockPosition`), used by e.g. `NetworkChunkPublisherUpdate`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignedBlockPos {
    /// Block X.
    pub x: i32,
    /// Block Y.
    pub y: i32,
    /// Block Z.
    pub z: i32,
}

impl SignedBlockPos {
    /// Encodes the signed block position.
    pub fn encode<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_var_i32(w, self.x)?;
        codec::write_var_i32(w, self.y)?;
        codec::write_var_i32(w, self.z)
    }

    /// Decodes the signed block position.
    pub fn decode<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        Ok(Self {
            x: codec::read_var_i32(r)?,
            y: codec::read_var_i32(r)?,
            z: codec::read_var_i32(r)?,
        })
    }
}
