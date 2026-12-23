//! Who a level event broadcast leaves out.

/// Who `ServerLevel.levelEvent` leaves out of the broadcast.
///
/// `LevelAccessor.levelEvent(int, BlockPos, int)` passes a null source, so the
/// acting player is included. `ComposterBlock.useItemOn` (and the hopper input
/// container) fill that way: event 1500, which the client turns into
/// `handleFill` (the fill particles and `playLocalSound`). A call that names
/// the player still excludes them. `collateral_break` is a later 2001 from
/// `destroyBlock` with no player, after the breaker's own `playerWillDestroy`.
/// The global events (1023 wither spawn, 1028 ender dragon death, 1038
/// end portal opening) go through `ServerLevel.globalLevelEvent`, which
/// sends to every player with no source exclusion at all, so they too
/// leave nobody out even when a caller names an acting player.
pub fn level_event_except(id: i32, acting: Option<u32>, collateral_break: bool) -> Option<u32> {
    if matches!(
        id,
        2015 | 1500
            | 1501
            | 1503
            | 1505
            | 1023
            | 1026
            | 1027
            | 1028
            | 1029
            | 1030
            | 1038
            | 1045
            | 1052
            | 2019
            | 2020
            | 3000
            | 3008
    ) || collateral_break
    {
        None
    } else {
        acting
    }
}

#[cfg(test)]
mod tests {
    use super::level_event_except;

    #[test]
    fn global_events_exclude_nobody() {
        // `ServerLevel.globalLevelEvent` (1023 wither spawn, 1028 ender
        // dragon death, 1038 end portal opening) sends to every player;
        // naming an acting player must not leave that player out, unlike
        // a source-named `levelEvent` such as 2001.
        for id in [1023, 1028, 1038] {
            assert_eq!(level_event_except(id, Some(7), false), None, "id {id}");
        }
        assert_eq!(level_event_except(2001, Some(7), false), Some(7));
    }
}
