pub mod play {
    //! Only the play-packet records vendored crates name (see crate docs).

    pub mod commands;
    pub use commands::{ARGUMENT_TYPES, ArgumentProperties, CommandNode, Commands};

    /// `NewMinecartBehavior.MinecartStep`: where a minecart is at the end
    /// of one of the server's steps along the track, its motion, its
    /// rotation (yRot, xRot) and the step's weight in the 3 ticks they are
    /// played over. Field-for-field the upstream packet record.
    #[derive(Clone, Debug, PartialEq)]
    pub struct MinecartStep {
        pub position: [f64; 3],
        pub movement: [f64; 3],
        pub yaw: i8,
        pub pitch: i8,
        pub weight: f32,
    }

    // Upstream's `packet!` gives every packet record an `OwnedHeap` impl
    // (as the copied `commands.rs` records keep); this shim record dropped
    // it, so retained-heap accounting over a `Vec<MinecartStep>` (the
    // minecart `lerp_steps`) did not compile at all. All fields are plain
    // scalars/arrays of scalars, so a step owns no heap.
    impl crate::retained::OwnedHeap for MinecartStep {
        fn owned_heap_bytes(&self) -> usize {
            let Self {
                position,
                movement,
                yaw,
                pitch,
                weight,
            } = self;
            0usize
                .saturating_add(
                    position
                        .iter()
                        .map(crate::retained::OwnedHeap::owned_heap_bytes)
                        .sum::<usize>(),
                )
                .saturating_add(
                    movement
                        .iter()
                        .map(crate::retained::OwnedHeap::owned_heap_bytes)
                        .sum::<usize>(),
                )
                .saturating_add(crate::retained::OwnedHeap::owned_heap_bytes(yaw))
                .saturating_add(crate::retained::OwnedHeap::owned_heap_bytes(pitch))
                .saturating_add(crate::retained::OwnedHeap::owned_heap_bytes(weight))
        }
    }

    #[cfg(test)]
    mod tests {
        use super::MinecartStep;
        use crate::retained::OwnedHeap;

        #[test]
        fn a_minecart_step_owns_no_heap_but_its_vec_buffer_counts() {
            let step = MinecartStep {
                position: [1.0, 64.0, -2.5],
                movement: [0.25, 0.0, -0.5],
                yaw: -64,
                pitch: 32,
                weight: 0.5,
            };
            assert_eq!(step.owned_heap_bytes(), 0);
            // The generic `Vec<T: OwnedHeap>` accounting the upstream
            // record supports: only the buffer counts, not the steps.
            let steps = vec![step.clone(), step];
            assert_eq!(
                steps.owned_heap_bytes(),
                steps.capacity() * std::mem::size_of::<MinecartStep>()
            );
            assert_eq!(Vec::<MinecartStep>::new().owned_heap_bytes(), 0);
        }
    }
}
