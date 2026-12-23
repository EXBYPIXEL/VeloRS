//! Copied from Horizon `horizon-client/src/join_seq/residency/member.rs`;
//! local fix: same-epoch `rebind` restores an extraction (tests local).
//! Identity metadata carried by a real non-list owner. Structural operations use
//! the same journal as joined storage; this object is not a lookup directory.
use super::{Change, Event, Identity, Journal, Owner, Source};
use crate::join_seq::JoinSeq;

#[derive(Debug)]
pub struct Member {
    join: JoinSeq,
    binding: Option<(Journal, Owner, Identity)>,
}
impl Default for Member {
    fn default() -> Self {
        Self {
            join: JoinSeq::next(),
            binding: None,
        }
    }
}
impl Member {
    pub fn join(&self) -> JoinSeq {
        self.join
    }

    pub fn identity(&self) -> Option<Identity> {
        self.binding.as_ref().map(|(_, _, identity)| *identity)
    }

    pub fn location(&self) -> Option<super::table::Location> {
        self.binding
            .as_ref()
            .map(|(_, owner, identity)| super::table::Location {
                owner: *owner,
                join: identity.join,
                source: identity.source,
            })
    }

    /// Replace an actual identity (not a dimension transfer) with a fresh generation.
    pub fn renew(&mut self) {
        self.retire();
        self.join = JoinSeq::next();
    }

    /// Bind or transfer the owner's current identity. Rebinding an epoch or a
    /// temporary extraction restores membership through the ordinary INSTALL.
    pub fn bind(
        &mut self,
        journal: &Journal,
        owner: Owner,
        id: u32,
        source: Source,
        known_uuid: Option<[i32; 4]>,
    ) -> bool {
        if self.binding.as_ref().is_some_and(|(_, _, old)| {
            old.id.get() != id || old.source != source || old.details.known_uuid != known_uuid
        }) {
            self.renew();
        }
        let next = Identity::new(id, self.join)
            .map(|identity| identity.at_source(source).with_known_uuid(known_uuid));
        if let Some((bound, old_owner, old_identity)) = &self.binding
            && bound.same_epoch(journal)
            && *old_owner == owner
            && Some(*old_identity) == next
        {
            return false;
        }
        self.retire();
        if let Some(identity) = next {
            journal.push(Event {
                owner,
                change: Change::Install(identity),
            });
            self.binding = Some((journal.clone(), owner, identity));
            return true;
        }
        false
    }

    /// Rebind an owner whose payload is currently lent outside its slot.
    pub fn rebind(&mut self, journal: &Journal) {
        if let Some((bound, owner, identity)) = self.binding.as_ref() {
            let (same_epoch, owner, identity) = (bound.same_epoch(journal), *owner, *identity);
            if same_epoch {
                // `bind` is an idempotent sync: for the current owner and
                // identity it early-returns without emitting anything, so it
                // cannot undo a temporary extraction. Restore membership
                // with a bare INSTALL instead: the table keeps the existing
                // row and admission (preserving order) and clears the
                // extracted marker, where a Remove+Install pair would
                // re-admit at the end with a fresh admission.
                journal.push(Event {
                    owner,
                    change: Change::Install(identity),
                });
                return;
            }
            self.bind(
                journal,
                owner,
                identity.id.get(),
                identity.source,
                identity.details.known_uuid,
            );
        }
    }

    pub fn extract(&self) {
        self.emit(Change::Extract);
    }
    pub fn put_back(&self) {
        self.emit(Change::PutBack);
    }
    pub fn retire(&mut self) {
        self.emit(Change::Remove);
        self.binding = None;
    }
    fn emit(&self, change: fn(Identity) -> Change) {
        if let Some((journal, owner, identity)) = &self.binding {
            journal.push(Event {
                owner: *owner,
                change: change(*identity),
            });
        }
    }
}
impl Drop for Member {
    fn drop(&mut self) {
        self.retire();
    }
}

#[cfg(test)]
mod tests {
    use super::super::Kind;
    use super::*;
    use mod_api::DimensionKey;

    #[test]
    fn rebind_same_epoch_restores_an_extracted_member_via_install() {
        let journal = Journal::default();
        let owner = Owner {
            dimension: DimensionKey::OVERWORLD,
            kind: Kind::Mob,
        };
        let mut member = Member::default();
        assert!(member.bind(&journal, owner, 7, Source::Ordinary, None));
        let identity = member.identity().unwrap();
        let join = member.join();
        let mut events = Vec::new();
        journal.drain_into(&mut events);
        assert_eq!(
            events,
            [Event {
                owner,
                change: Change::Install(identity),
            }]
        );

        // Payload lent out of its slot, then rebound in the same epoch:
        // membership must be restored through an ordinary INSTALL carrying
        // the same identity/generation, with no Remove and no renew.
        member.extract();
        member.rebind(&journal);
        events.clear();
        journal.drain_into(&mut events);
        assert_eq!(
            events,
            [
                Event {
                    owner,
                    change: Change::Extract(identity),
                },
                Event {
                    owner,
                    change: Change::Install(identity),
                },
            ]
        );
        assert_eq!(member.identity(), Some(identity));
        assert_eq!(member.join(), join);
    }
}
