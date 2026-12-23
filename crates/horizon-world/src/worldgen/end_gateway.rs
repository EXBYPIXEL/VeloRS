//! End gateway structure placement and conditional block-entity configuration.
//!
//! Copied from Horizon (`EndGatewayFeature.place`); the 3x5x3 stamp shape
//! below is that copied logic, kept as the single owner. Bedrock
//! harmonization: the same shape is exposed in plain offset terms
//! (`bedrock_gateway_cell` / `bedrock_stamp_fits`) so the Bedrock bridge
//! validates stamps against this owner instead of restating the table, and
//! the config codec matches vanilla (`exact` optional, default false — the
//! ring-gateway configured feature carries an empty config object). All
//! three blocks (air/bedrock/end_gateway) exist under identical names in
//! Bedrock 1.21.50, so no name translation is needed at this boundary.
use super::{
    DecodeError, Object,
    block_feature::FeatureBlockBindings,
    feature::FeatureWorld,
    integer, optional,
    placement::{PlacementContext, PlacementQueryError},
};
use crate::registry::BlockStateId;
use serde_json::value::RawValue;

#[derive(Clone, Debug)]
pub struct EndGatewayFeature {
    exit: Option<[i32; 3]>,
    exact: bool,
    air: BlockStateId,
    bedrock: BlockStateId,
    gateway: BlockStateId,
}
#[derive(Debug)]
pub enum EndGatewayError<E> {
    World(E),
    Query(PlacementQueryError),
    WorkLimit,
}
impl<E: std::fmt::Display> std::fmt::Display for EndGatewayError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::World(e) => e.fmt(f),
            Self::Query(e) => e.fmt(f),
            Self::WorkLimit => f.write_str("end gateway work limit exceeded"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for EndGatewayError<E> {}

/// One cell of the copied 3x5x3 gateway stamp, in plain terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BedrockGatewayCell {
    Air,
    Bedrock,
    Gateway,
}
impl BedrockGatewayCell {
    /// Bedrock 1.21.50 block name; identical to the Java/Horizon name.
    pub fn bedrock_name(self) -> &'static str {
        match self {
            Self::Air => "minecraft:air",
            Self::Bedrock => "minecraft:bedrock",
            Self::Gateway => "minecraft:end_gateway",
        }
    }
}

/// Single owner of the stamp shape: which cell sits at `offset` from the
/// gateway centre. `None` outside the 3x5x3 box (|dx| <= 1, |dy| <= 2,
/// |dz| <= 1). Centre is the gateway, the gateway-Y ring is air, the
/// |dy| = 2 caps are bedrock only on the centre column, |dy| = 1 is the
/// bedrock cross (dx == 0 || dz == 0), everything else air — 12 bedrock /
/// 1 gateway / 32 air over the box. `place` writes through this and the
/// Bedrock bridge validates against it; neither restates the table.
pub fn bedrock_gateway_cell(offset: [i32; 3]) -> Option<BedrockGatewayCell> {
    let [dx, dy, dz] = offset;
    // Range checks, not `abs()`: `i32::MIN.abs()` overflows (panics in
    // debug, wraps negative in release), which let an extreme offset
    // pass as in-box and classify as air/bedrock instead of refused.
    if !(-1..=1).contains(&dx) || !(-2..=2).contains(&dy) || !(-1..=1).contains(&dz) {
        return None;
    }
    Some(if offset == [0, 0, 0] {
        BedrockGatewayCell::Gateway
    } else if dy == 0 {
        BedrockGatewayCell::Air
    } else if dy == -2 || dy == 2 {
        if dx == 0 && dz == 0 {
            BedrockGatewayCell::Bedrock
        } else {
            BedrockGatewayCell::Air
        }
    } else if dx == 0 || dz == 0 {
        BedrockGatewayCell::Bedrock
    } else {
        BedrockGatewayCell::Air
    })
}

/// Whether the whole 3x5x3 stamp box around `origin` fits in `i32` on
/// every axis, so no stamp cell wraps. Callers that stamp by absolute
/// position fail closed when this is false.
pub fn bedrock_stamp_fits(origin: [i32; 3]) -> bool {
    origin[0].checked_sub(1).is_some()
        && origin[0].checked_add(1).is_some()
        && origin[1].checked_sub(2).is_some()
        && origin[1].checked_add(2).is_some()
        && origin[2].checked_sub(1).is_some()
        && origin[2].checked_add(1).is_some()
}

impl EndGatewayFeature {
    pub fn from_json(json: &str, bindings: &FeatureBlockBindings<'_>) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        // Vanilla `EndGatewayConfiguration` codec:
        // `Codec.BOOL.optionalFieldOf("exact", false)` — the ring-gateway
        // configured feature (`minecraft:end_gateway`) has an empty
        // config; only `end_gateway_return` sets exit + exact.
        let exact = optional(&object, "exact")
            .map(|raw| serde_json::from_str(raw.get()))
            .transpose()?
            .unwrap_or(false);
        let exit = optional(&object, "exit")
            .map(|raw| {
                let values: Vec<Box<RawValue>> = serde_json::from_str(raw.get())?;
                if values.len() != 3 {
                    return Err(DecodeError::Field("gateway exit"));
                }
                Ok([
                    integer(&values[0])?,
                    integer(&values[1])?,
                    integer(&values[2])?,
                ])
            })
            .transpose()?;
        let get = |name| {
            bindings
                .registry()
                .default_state(name)
                .ok_or_else(|| DecodeError::Registry(format!("unknown gateway block {name}")))
        };
        Ok(Self {
            exit,
            exact,
            air: get("minecraft:air")?,
            bedrock: get("minecraft:bedrock")?,
            gateway: get("minecraft:end_gateway")?,
        })
    }
    pub fn place<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        origin: [i32; 3],
    ) -> Result<bool, EndGatewayError<W::Error>> {
        // Fail closed at the i32 edge instead of wrapping stamp cells
        // to the opposite side of the world; only the Bedrock bridge
        // caller guarded it (`bedrock_stamp_fits`), the feature-graph
        // caller did not. No partial stamp is written.
        if !bedrock_stamp_fits(origin) {
            return Ok(false);
        }
        // The stamp is a fixed 3x5x3 box, so walk it directly instead
        // of the old generic box iterator, which recomputed sizes and
        // did three divisions/modulos plus work-limit bookkeeping for
        // every one of the 45 cells. Loop nesting preserves the exact
        // old write order (x fastest, then y, then z), and the fits
        // check above makes every `origin + offset` overflow-free.
        for dz in -1..=1 {
            for dy in -2..=2 {
                for dx in -1..=1 {
                    let cell_offset = [dx, dy, dz];
                    let p = [origin[0] + dx, origin[1] + dy, origin[2] + dz];
                    let state = match bedrock_gateway_cell(cell_offset) {
                        Some(BedrockGatewayCell::Gateway) => self.gateway,
                        Some(BedrockGatewayCell::Bedrock) => self.bedrock,
                        Some(BedrockGatewayCell::Air) | None => self.air,
                    };
                    world
                        .set_block(p, state, 3)
                        .map_err(EndGatewayError::World)?;
                }
            }
        }
        // Configure only after the whole stamp is written, as native
        // `EndGatewayFeature.place` does (entity lookup after the box
        // loop). Configuring mid-stamp meant a query error aborted
        // placement with the top cross/cap and far half unwritten — a
        // half-built gateway native never produces. Native also looks
        // up the entity even when the centre write returned false, so
        // the ignored `set_block` result above stays ignored.
        if let Some(exit) = self.exit {
            world
                .configure_end_gateway(origin, exit, self.exact)
                .map_err(EndGatewayError::Query)?;
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamp_shape_counts_and_pins() {
        let (mut bedrock, mut gateway, mut air) = (0, 0, 0);
        for dx in -1..=1 {
            for dy in -2..=2 {
                for dz in -1..=1 {
                    match bedrock_gateway_cell([dx, dy, dz]) {
                        Some(BedrockGatewayCell::Bedrock) => bedrock += 1,
                        Some(BedrockGatewayCell::Gateway) => gateway += 1,
                        Some(BedrockGatewayCell::Air) => air += 1,
                        None => panic!("in-box offset refused"),
                    }
                }
            }
        }
        assert_eq!((bedrock, gateway, air), (12, 1, 32));
        assert_eq!(
            bedrock_gateway_cell([0, 0, 0]),
            Some(BedrockGatewayCell::Gateway)
        );
        // Caps: bedrock only on the centre column.
        assert_eq!(
            bedrock_gateway_cell([0, 2, 0]),
            Some(BedrockGatewayCell::Bedrock)
        );
        assert_eq!(
            bedrock_gateway_cell([1, -2, 0]),
            Some(BedrockGatewayCell::Air)
        );
        // Cross at |dy| = 1, ring at dy = 0.
        assert_eq!(
            bedrock_gateway_cell([1, 1, 0]),
            Some(BedrockGatewayCell::Bedrock)
        );
        assert_eq!(
            bedrock_gateway_cell([1, 1, 1]),
            Some(BedrockGatewayCell::Air)
        );
        assert_eq!(
            bedrock_gateway_cell([1, 0, 0]),
            Some(BedrockGatewayCell::Air)
        );
        // Outside the box is refused, never guessed.
        assert_eq!(bedrock_gateway_cell([2, 0, 0]), None);
        assert_eq!(bedrock_gateway_cell([0, 3, 0]), None);
        assert_eq!(bedrock_gateway_cell([0, 0, -2]), None);
        // Extreme offsets are refused, never wrapped into the box
        // (`i32::MIN.abs()` overflowed the old check).
        assert_eq!(bedrock_gateway_cell([i32::MIN, 0, 0]), None);
        assert_eq!(bedrock_gateway_cell([0, i32::MIN, 0]), None);
        assert_eq!(bedrock_gateway_cell([0, 0, i32::MIN]), None);
        assert_eq!(bedrock_gateway_cell([i32::MAX, i32::MAX, i32::MAX]), None);
        assert_eq!(
            BedrockGatewayCell::Gateway.bedrock_name(),
            "minecraft:end_gateway"
        );
    }

    #[test]
    fn stamp_fits_edges() {
        assert!(bedrock_stamp_fits([96, 75, 0]));
        assert!(bedrock_stamp_fits([i32::MAX - 1, i32::MAX - 2, 0]));
        assert!(!bedrock_stamp_fits([i32::MAX, 75, 0]));
        assert!(!bedrock_stamp_fits([0, i32::MIN + 1, 0]));
        assert!(!bedrock_stamp_fits([0, 75, i32::MIN]));
    }

    #[derive(Debug, PartialEq, Eq)]
    enum Event {
        Write([i32; 3], BlockStateId, i32),
        Configure([i32; 3], [i32; 3], bool),
    }
    #[derive(Default)]
    struct World {
        events: Vec<Event>,
        fail_configure: bool,
    }
    impl FeatureWorld for World {
        type Error = String;
        fn block(&mut self, _position: [i32; 3]) -> Result<BlockStateId, String> {
            Ok(BlockStateId(10))
        }
        fn set_block(
            &mut self,
            position: [i32; 3],
            state: BlockStateId,
            flags: i32,
        ) -> Result<bool, String> {
            self.events.push(Event::Write(position, state, flags));
            Ok(true)
        }
    }
    impl PlacementContext for World {
        fn configure_end_gateway(
            &mut self,
            position: [i32; 3],
            exit: [i32; 3],
            exact: bool,
        ) -> Result<(), PlacementQueryError> {
            self.events.push(Event::Configure(position, exit, exact));
            if self.fail_configure {
                return Err(PlacementQueryError::Unavailable);
            }
            Ok(())
        }
        fn generation(&self) -> super::super::anchor::WorldGenerationContext {
            super::super::anchor::WorldGenerationContext::new(-64, 384, 63)
        }
        fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
            Ok(-64)
        }
        fn height(
            &mut self,
            _: crate::heightmap::HeightmapType,
            _: i32,
            _: i32,
        ) -> Result<i32, PlacementQueryError> {
            Ok(64)
        }
    }

    #[test]
    fn place_writes_stamp_in_order_and_configures_centre_once() {
        // Regression for the direct-loop rewrite: the write sequence
        // (x fastest, then y, then z), flags, and states must match
        // the old generic box iterator exactly, and the single centre
        // configure comes last, after the whole stamp (native order).
        let feature = EndGatewayFeature {
            exit: Some([100, 50, 0]),
            exact: true,
            air: BlockStateId(10),
            bedrock: BlockStateId(11),
            gateway: BlockStateId(12),
        };
        let origin = [96, 75, -32];
        let mut world = World::default();
        assert!(feature.place(&mut world, origin).unwrap());

        let mut expected = Vec::new();
        for dz in -1..=1 {
            for dy in -2..=2 {
                for dx in -1..=1 {
                    let state = match bedrock_gateway_cell([dx, dy, dz]) {
                        Some(BedrockGatewayCell::Gateway) => BlockStateId(12),
                        Some(BedrockGatewayCell::Bedrock) => BlockStateId(11),
                        _ => BlockStateId(10),
                    };
                    let p = [origin[0] + dx, origin[1] + dy, origin[2] + dz];
                    expected.push(Event::Write(p, state, 3));
                }
            }
        }
        expected.push(Event::Configure(origin, [100, 50, 0], true));
        assert_eq!(world.events.len(), 46);
        assert_eq!(world.events, expected);

        // At the i32 edge the stamp is refused whole: no partial writes.
        let mut world = World::default();
        assert!(!feature.place(&mut world, [i32::MAX, 75, 0]).unwrap());
        assert!(world.events.is_empty());
    }

    #[test]
    fn configure_failure_leaves_complete_stamp() {
        // Regression: configure used to run mid-stamp (right after the
        // centre write), so a query error aborted placement with the
        // top cross/cap and far half unwritten. Native configures
        // after the box loop; the error must surface only once all 45
        // cells are written.
        let feature = EndGatewayFeature {
            exit: Some([100, 50, 0]),
            exact: false,
            air: BlockStateId(10),
            bedrock: BlockStateId(11),
            gateway: BlockStateId(12),
        };
        let origin = [96, 75, -32];
        let mut world = World {
            fail_configure: true,
            ..World::default()
        };
        let err = feature.place(&mut world, origin).unwrap_err();
        assert!(matches!(
            err,
            EndGatewayError::Query(PlacementQueryError::Unavailable)
        ));
        let writes = world
            .events
            .iter()
            .filter(|e| matches!(e, Event::Write(..)))
            .count();
        assert_eq!(writes, 45);
        assert_eq!(
            world.events.last(),
            Some(&Event::Configure(origin, [100, 50, 0], false))
        );
    }
}
