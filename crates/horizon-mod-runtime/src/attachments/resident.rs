//! Owning storage for a resident holder, distinct from detached map snapshots.

use super::{
    AttachmentAccess, AttachmentError, AttachmentHost, AttachmentLifetime, AttachmentRegistration,
    Attachments, Holder, index::AttachmentIndex,
};
use std::{
    hash::Hash,
    ops::{Deref, DerefMut},
    sync::{Arc, Mutex},
};

/// Canonical storage whose lifetime is independent of borrowed map contents.
///
/// Moves preserve publication. Clones contain detached data only, so saving or
/// journaling a clone never owns the original holder's residency.
#[doc(hidden)]
#[derive(Clone, Debug, Default)]
pub struct ResidentAttachments {
    contents: Attachments,
    lifetime: AttachmentLifetime,
}

impl ResidentAttachments {
    /// Bind the owning storage, not a borrowed data map.
    pub fn bind_index<H: Copy + Eq + Hash + Send + Sync + 'static>(
        &mut self,
        index: &Arc<Mutex<AttachmentIndex<H>>>,
        holder: H,
    ) -> AttachmentRegistration {
        let binding = self.contents.bind_index(index, holder);
        self.lifetime = AttachmentLifetime::new(binding.clone());
        binding
    }

    /// Copy the current registration without owning its lifetime.
    pub fn registration(&self) -> Option<AttachmentRegistration> {
        self.lifetime.registration()
    }

    /// Borrow the current registration without cloning its `Arc`.
    pub fn registration_ref(&self) -> Option<&AttachmentRegistration> {
        self.lifetime.registration_ref()
    }

    /// Retire before a removed owner is returned or retained across callbacks.
    ///
    /// Also detach the contents' own binding: leaving it in place made
    /// `has_index_binding` disagree with `registration` after retirement, and
    /// a binding created directly on the contents (through the host accessor
    /// or `DerefMut`) was owned by no lifetime slot, so it survived the
    /// owner's drop and leaked its index rows. Unbinding an already-retired
    /// registration is a no-op, so the shared-registration case is safe.
    pub fn retire(&mut self) {
        self.lifetime = AttachmentLifetime::default();
        self.contents.unbind_index();
    }
}

impl super::HasAttachmentLifetime for ResidentAttachments {
    fn attachment_lifetime(&mut self) -> &mut AttachmentLifetime {
        &mut self.lifetime
    }
}

impl Drop for ResidentAttachments {
    fn drop(&mut self) {
        self.retire();
    }
}

impl Deref for ResidentAttachments {
    type Target = Attachments;
    fn deref(&self) -> &Self::Target {
        &self.contents
    }
}

impl DerefMut for ResidentAttachments {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.contents
    }
}

impl AttachmentHost for ResidentAttachments {
    fn attachments(
        &mut self,
        _: Holder,
        _: AttachmentAccess,
    ) -> Result<&mut Attachments, AttachmentError> {
        Ok(&mut self.contents)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attachments::{AttachmentType, HasAttachmentLifetime, index::AttachmentIndex};

    #[test]
    fn real_wrapper_lifetime_owns_external_store_registration_through_moves_and_clones() {
        static VALUE: AttachmentType<i32> = AttachmentType {
            namespace: "test",
            name: "resident_lifetime",
            default: || 0,
            codec: None,
            copy_on_death: false,
            sync: false,
        };
        let index = Arc::new(Mutex::new(AttachmentIndex::<u32>::default()));
        let mut map = Attachments::default();
        VALUE.set(&mut map, Holder::Level, 7).unwrap();
        let mut owner = ResidentAttachments::default();
        owner.attachment_lifetime().bind(&mut map, &index, 19);
        let key = ("test".into(), "resident_lifetime".into());
        let rows = index.lock().unwrap().snapshot(&key);
        assert_eq!(rows[0].holder, 19);
        assert_eq!(rows[0].entry.read(&VALUE), Ok(&7));
        drop(owner.clone());
        let moved = vec![owner];
        assert_eq!(index.lock().unwrap().snapshot(&key).len(), 1);
        drop(moved);
        assert!(index.lock().unwrap().snapshot(&key).is_empty());
        VALUE.set(&mut map, Holder::Level, 23).unwrap();
        assert!(index.lock().unwrap().snapshot(&key).is_empty());
        assert_eq!(VALUE.get(&mut map, Holder::Level), Ok(23));
        assert_eq!(rows[0].entry.read(&VALUE), Ok(&7));
    }

    #[test]
    fn retire_and_drop_also_detach_the_contents_binding() {
        static VALUE: AttachmentType<i32> = AttachmentType {
            namespace: "test",
            name: "resident_retire_detaches",
            default: || 0,
            codec: None,
            copy_on_death: false,
            sync: false,
        };
        let index = Arc::new(Mutex::new(AttachmentIndex::<u32>::default()));
        let key = ("test".into(), "resident_retire_detaches".into());
        let mut owner = ResidentAttachments::default();
        VALUE.set(&mut *owner, Holder::Level, 7).unwrap();
        owner.bind_index(&index, 19);
        assert!(owner.has_index_binding());
        assert_eq!(index.lock().unwrap().snapshot(&key).len(), 1);
        owner.retire();
        assert!(owner.registration().is_none());
        assert!(!owner.has_index_binding());
        assert!(index.lock().unwrap().snapshot(&key).is_empty());
        VALUE.set(&mut *owner, Holder::Level, 23).unwrap();
        assert!(index.lock().unwrap().snapshot(&key).is_empty());
        assert_eq!(VALUE.get(&mut *owner, Holder::Level), Ok(23));

        // A binding made directly on the contents, bypassing the lifetime
        // slot, must still not outlive its owner.
        let mut host_bound = ResidentAttachments::default();
        VALUE.set(&mut *host_bound, Holder::Level, 5).unwrap();
        host_bound
            .attachments(Holder::Level, AttachmentAccess::Store)
            .unwrap()
            .bind_index(&index, 20);
        assert_eq!(index.lock().unwrap().snapshot(&key).len(), 1);
        drop(host_bound);
        assert!(index.lock().unwrap().snapshot(&key).is_empty());
    }
}
