//! Backend-neutral resource identity, caching and lifecycle management.
//!
//! CUI never opens files or performs network requests. A host consumes newly
//! requested descriptors, loads them asynchronously, then reports completion
//! through [`ResourceRegistry::mark_ready`] or [`ResourceRegistry::mark_failed`].

use std::collections::BTreeMap;
use std::fmt;
use std::marker::PhantomData;

/// Resource categories supported by the shared UI runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ResourceKind { Image, Font, Icon, Texture, Vector }

/// Marker implemented by each typed resource handle category.
pub trait ResourceType: 'static { const KIND: ResourceKind; }

#[derive(Debug)] pub enum Image {}
impl ResourceType for Image { const KIND: ResourceKind = ResourceKind::Image; }
#[derive(Debug)] pub enum Font {}
impl ResourceType for Font { const KIND: ResourceKind = ResourceKind::Font; }
#[derive(Debug)] pub enum Icon {}
impl ResourceType for Icon { const KIND: ResourceKind = ResourceKind::Icon; }
#[derive(Debug)] pub enum Texture {}
impl ResourceType for Texture { const KIND: ResourceKind = ResourceKind::Texture; }
#[derive(Debug)] pub enum Vector {}
impl ResourceType for Vector { const KIND: ResourceKind = ResourceKind::Vector; }

/// Strongly typed identifier. Handles are lightweight and may be cloned.
pub struct ResourceHandle<T: ResourceType> { id: u64, incarnation: u64, marker: PhantomData<fn() -> T> }
impl<T: ResourceType> ResourceHandle<T> {
    fn new(id: u64, incarnation: u64) -> Self { Self { id, incarnation, marker: PhantomData } }
    pub fn id(self) -> u64 { self.id }
}
impl<T: ResourceType> Copy for ResourceHandle<T> {}
impl<T: ResourceType> Clone for ResourceHandle<T> { fn clone(&self) -> Self { *self } }
impl<T: ResourceType> PartialEq for ResourceHandle<T> { fn eq(&self, other: &Self) -> bool { self.id == other.id && self.incarnation == other.incarnation } }
impl<T: ResourceType> Eq for ResourceHandle<T> {}
impl<T: ResourceType> std::hash::Hash for ResourceHandle<T> { fn hash<H: std::hash::Hasher>(&self, state: &mut H) { std::hash::Hash::hash(&self.id, state); std::hash::Hash::hash(&self.incarnation, state); } }
impl<T: ResourceType> fmt::Debug for ResourceHandle<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.debug_tuple("ResourceHandle").field(&self.id).field(&self.incarnation).finish() }
}

/// Theme-aware variant for density and color-scheme-specific assets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ColorScheme { #[default] Any, Light, Dark, HighContrast }

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ResourceVariant {
    /// Scale factor in thousandths: 1000 = 1x, 1500 = 1.5x, 2000 = 2x.
    pub scale_milli: u16,
    pub color_scheme: ColorScheme,
}
impl Default for ResourceVariant {
    fn default() -> Self { Self::ONE_X }
}
impl ResourceVariant {
    pub const ONE_X: Self = Self { scale_milli: 1000, color_scheme: ColorScheme::Any };
    pub fn new(scale_factor: f32, color_scheme: ColorScheme) -> Result<Self, ResourceError> {
        if !scale_factor.is_finite() || !(0.25..=8.0).contains(&scale_factor) { return Err(ResourceError::InvalidScale); }
        Ok(Self { scale_milli: (scale_factor * 1000.0).round() as u16, color_scheme })
    }
}

/// Stable host-resolvable resource descriptor. `source` is an opaque URI/path;
/// the host decides how and whether it can be resolved.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ResourceDescriptor {
    pub source: String,
    pub mime_type: Option<String>,
    pub variant: ResourceVariant,
}
impl ResourceDescriptor {
    pub fn new(source: impl Into<String>) -> Result<Self, ResourceError> {
        let source = source.into();
        if source.trim().is_empty() || source.len() > 4096 { return Err(ResourceError::InvalidSource); }
        Ok(Self { source, mime_type: None, variant: ResourceVariant::ONE_X })
    }
    pub fn with_mime_type(mut self, mime: impl Into<String>) -> Self { self.mime_type = Some(mime.into()); self }
    pub fn with_variant(mut self, variant: ResourceVariant) -> Self { self.variant = variant; self }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResourceState { Pending, Ready { revision: u64 }, Failed { message: String } }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResourceError { InvalidSource, InvalidScale, UnknownHandle, WrongKind, ReferenceUnderflow }
impl fmt::Display for ResourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidSource => "resource source must be non-empty and at most 4096 bytes",
            Self::InvalidScale => "resource scale factor must be finite and between 0.25x and 8x",
            Self::UnknownHandle => "resource handle is not registered",
            Self::WrongKind => "resource handle has a different resource kind",
            Self::ReferenceUnderflow => "resource reference count is already zero",
        })
    }
}
impl std::error::Error for ResourceError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceRequest<T: ResourceType> {
    pub handle: ResourceHandle<T>,
    /// True only for the first request for this exact key; host should enqueue I/O.
    pub should_load: bool,
}

/// Immutable ticket identifying one particular asynchronous load attempt.
/// A ticket becomes stale after a retry, successful completion, failure, or
/// release. Pass the ticket between worker and UI threads instead of keeping
/// a separately copied handle and generation number.
pub struct ResourceLoadToken<T: ResourceType> {
    pub handle: ResourceHandle<T>,
    pub generation: u64,
}
impl<T: ResourceType> Copy for ResourceLoadToken<T> {}
impl<T: ResourceType> Clone for ResourceLoadToken<T> { fn clone(&self) -> Self { *self } }
impl<T: ResourceType> fmt::Debug for ResourceLoadToken<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResourceLoadToken").field("handle", &self.handle).field("generation", &self.generation).finish()
    }
}

#[derive(Clone, Debug)]
struct Entry { kind: ResourceKind, descriptor: ResourceDescriptor, state: ResourceState, references: usize, generation: u64, incarnation: u64 }

/// Point-in-time resource registry counters. These values describe metadata
/// tracked by CUI; decoded/GPU memory remains owned by the host renderer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResourceStats {
    pub total: usize,
    pub pending: usize,
    pub ready: usize,
    pub failed: usize,
    pub images: usize,
    pub fonts: usize,
    pub icons: usize,
    pub textures: usize,
    pub vectors: usize,
    pub references: usize,
}

/// Deduplicating registry. It stores metadata only, never decoded pixel/font data.
#[derive(Clone, Debug, Default)]
pub struct ResourceRegistry {
    next_id: u64,
    next_incarnation: u64,
    entries: BTreeMap<u64, Entry>,
    keys: BTreeMap<(ResourceKind, ResourceDescriptor), u64>,
}
impl ResourceRegistry {
    pub fn new() -> Self { Self { next_id: 1, next_incarnation: 1, ..Self::default() } }

    pub fn request<T: ResourceType>(&mut self, descriptor: ResourceDescriptor) -> ResourceRequest<T> {
        let key = (T::KIND, descriptor.clone());
        if let Some(&id) = self.keys.get(&key) {
            if let Some(entry) = self.entries.get_mut(&id) {
                entry.references = entry.references.saturating_add(1);
                return ResourceRequest { handle: ResourceHandle::new(id, entry.incarnation), should_load: false };
            }
        }
        // Wrap safely instead of saturating at u64::MAX: saturation would
        // repeatedly reuse the final ID and overwrite a still-live resource.
        let mut id = self.next_id.max(1);
        while self.entries.contains_key(&id) {
            id = id.wrapping_add(1);
            if id == 0 { id = 1; }
        }
        self.next_id = id.wrapping_add(1);
        if self.next_id == 0 { self.next_id = 1; }
        // An ID may eventually be reused after allocator wraparound. The
        // incarnation makes old copied handles permanently stale in practice.
        let mut incarnation = self.next_incarnation.max(1);
        while self.entries.values().any(|entry| entry.incarnation == incarnation) {
            incarnation = incarnation.wrapping_add(1);
            if incarnation == 0 { incarnation = 1; }
        }
        self.next_incarnation = incarnation.wrapping_add(1);
        if self.next_incarnation == 0 { self.next_incarnation = 1; }
        self.entries.insert(id, Entry { kind: T::KIND, descriptor: descriptor.clone(), state: ResourceState::Pending, references: 1, generation: 1, incarnation });
        self.keys.insert(key, id);
        ResourceRequest { handle: ResourceHandle::new(id, incarnation), should_load: true }
    }

    /// Returns the current asynchronous load generation for a resource.
    /// Capture this value when scheduling work and pass it to the token-aware
    /// completion methods. A retry advances the generation.
    pub fn generation<T: ResourceType>(&self, handle: ResourceHandle<T>) -> Result<u64, ResourceError> {
        let entry = self.entries.get(&handle.id).filter(|entry| entry.incarnation == handle.incarnation).ok_or(ResourceError::UnknownHandle)?;
        if entry.kind != T::KIND { return Err(ResourceError::WrongKind); }
        Ok(entry.generation)
    }

    pub fn state<T: ResourceType>(&self, handle: ResourceHandle<T>) -> Result<&ResourceState, ResourceError> {
        let entry = self.entries.get(&handle.id).filter(|entry| entry.incarnation == handle.incarnation).ok_or(ResourceError::UnknownHandle)?;
        if entry.kind != T::KIND { return Err(ResourceError::WrongKind); }
        Ok(&entry.state)
    }

    pub fn descriptor<T: ResourceType>(&self, handle: ResourceHandle<T>) -> Result<&ResourceDescriptor, ResourceError> {
        let entry = self.entries.get(&handle.id).filter(|entry| entry.incarnation == handle.incarnation).ok_or(ResourceError::UnknownHandle)?;
        if entry.kind != T::KIND { return Err(ResourceError::WrongKind); }
        Ok(&entry.descriptor)
    }

    pub fn mark_ready<T: ResourceType>(&mut self, handle: ResourceHandle<T>, revision: u64) -> Result<(), ResourceError> {
        let entry = self.entries.get_mut(&handle.id).filter(|entry| entry.incarnation == handle.incarnation).ok_or(ResourceError::UnknownHandle)?;
        if entry.kind != T::KIND { return Err(ResourceError::WrongKind); }
        entry.state = ResourceState::Ready { revision };
        Ok(())
    }

    /// Captures a ticket for the current load attempt. The ticket can be sent
    /// to a worker and later checked/completed without separately tracking a
    /// generation counter. It is current only while the resource is pending.
    pub fn load_token<T: ResourceType>(
        &self,
        handle: ResourceHandle<T>,
    ) -> Result<ResourceLoadToken<T>, ResourceError> {
        Ok(ResourceLoadToken { handle, generation: self.generation(handle)? })
    }

    /// Returns whether a worker ticket still represents the active pending load.
    pub fn is_load_token_current<T: ResourceType>(
        &self,
        token: ResourceLoadToken<T>,
    ) -> Result<bool, ResourceError> {
        self.is_generation_current(token.handle, token.generation)
    }

    /// Completes a worker ticket successfully. Stale tickets are ignored and
    /// return `Ok(false)` rather than mutating a newer resource revision.
    pub fn complete_load<T: ResourceType>(
        &mut self,
        token: ResourceLoadToken<T>,
        revision: u64,
    ) -> Result<bool, ResourceError> {
        self.mark_ready_for_generation(token.handle, token.generation, revision)
    }

    /// Completes a worker ticket with an error. Stale tickets are ignored.
    pub fn fail_load<T: ResourceType>(
        &mut self,
        token: ResourceLoadToken<T>,
        message: impl Into<String>,
    ) -> Result<bool, ResourceError> {
        self.mark_failed_for_generation(token.handle, token.generation, message)
    }

    /// Starts a new asynchronous load attempt and returns its generation token.
    /// Completion callbacks must use the token-aware methods below so a late
    /// result from an older attempt cannot overwrite a newer retry.
    pub fn begin_reload<T: ResourceType>(&mut self, handle: ResourceHandle<T>) -> Result<u64, ResourceError> {
        let entry = self.entries.get_mut(&handle.id).filter(|entry| entry.incarnation == handle.incarnation).ok_or(ResourceError::UnknownHandle)?;
        if entry.kind != T::KIND { return Err(ResourceError::WrongKind); }
        entry.generation = entry.generation.wrapping_add(1);
        if entry.generation == 0 { entry.generation = 1; }
        entry.state = ResourceState::Pending;
        Ok(entry.generation)
    }

    /// Checks whether an asynchronous task still belongs to the current load.
    /// Hosts can use this before expensive decode/upload stages to abandon work
    /// that was superseded by `begin_reload` or whose handle was released.
    pub fn is_generation_current<T: ResourceType>(
        &self,
        handle: ResourceHandle<T>,
        generation: u64,
    ) -> Result<bool, ResourceError> {
        let entry = self.entries.get(&handle.id)
            .filter(|entry| entry.incarnation == handle.incarnation)
            .ok_or(ResourceError::UnknownHandle)?;
        if entry.kind != T::KIND { return Err(ResourceError::WrongKind); }
        Ok(generation == entry.generation && matches!(&entry.state, ResourceState::Pending))
    }

    /// Applies a successful load only if it belongs to the latest attempt.
    /// Returns `false` for stale completions, without mutating the entry.
    pub fn mark_ready_for_generation<T: ResourceType>(
        &mut self,
        handle: ResourceHandle<T>,
        generation: u64,
        revision: u64,
    ) -> Result<bool, ResourceError> {
        let entry = self.entries.get_mut(&handle.id).filter(|entry| entry.incarnation == handle.incarnation).ok_or(ResourceError::UnknownHandle)?;
        if entry.kind != T::KIND { return Err(ResourceError::WrongKind); }
        if generation != entry.generation || !matches!(&entry.state, ResourceState::Pending) { return Ok(false); }
        entry.state = ResourceState::Ready { revision };
        Ok(true)
    }

    /// Applies a failed load only if it belongs to the latest attempt.
    pub fn mark_failed_for_generation<T: ResourceType>(
        &mut self,
        handle: ResourceHandle<T>,
        generation: u64,
        message: impl Into<String>,
    ) -> Result<bool, ResourceError> {
        let entry = self.entries.get_mut(&handle.id).filter(|entry| entry.incarnation == handle.incarnation).ok_or(ResourceError::UnknownHandle)?;
        if entry.kind != T::KIND { return Err(ResourceError::WrongKind); }
        if generation != entry.generation || !matches!(&entry.state, ResourceState::Pending) { return Ok(false); }
        entry.state = ResourceState::Failed { message: message.into() };
        Ok(true)
    }

    pub fn mark_failed<T: ResourceType>(&mut self, handle: ResourceHandle<T>, message: impl Into<String>) -> Result<(), ResourceError> {
        let entry = self.entries.get_mut(&handle.id).filter(|entry| entry.incarnation == handle.incarnation).ok_or(ResourceError::UnknownHandle)?;
        if entry.kind != T::KIND { return Err(ResourceError::WrongKind); }
        entry.state = ResourceState::Failed { message: message.into() };
        Ok(())
    }

    /// Decrements a lease. At zero, metadata is evicted and the host may release
    /// the corresponding decoded/GPU allocation.
    pub fn release<T: ResourceType>(&mut self, handle: ResourceHandle<T>) -> Result<bool, ResourceError> {
        let entry = self.entries.get_mut(&handle.id).filter(|entry| entry.incarnation == handle.incarnation).ok_or(ResourceError::UnknownHandle)?;
        if entry.kind != T::KIND { return Err(ResourceError::WrongKind); }
        if entry.references == 0 { return Err(ResourceError::ReferenceUnderflow); }
        entry.references -= 1;
        if entry.references != 0 { return Ok(false); }
        let key = (entry.kind, entry.descriptor.clone());
        self.entries.remove(&handle.id);
        self.keys.remove(&key);
        Ok(true)
    }

    pub fn reference_count<T: ResourceType>(&self, handle: ResourceHandle<T>) -> Result<usize, ResourceError> {
        let entry = self.entries.get(&handle.id).filter(|entry| entry.incarnation == handle.incarnation).ok_or(ResourceError::UnknownHandle)?;
        if entry.kind != T::KIND { return Err(ResourceError::WrongKind); }
        Ok(entry.references)
    }

    /// Returns inexpensive aggregate counters for diagnostics and cache policy.
    /// The snapshot does not expose internal entries or renderer allocations.
    pub fn stats(&self) -> ResourceStats {
        let mut stats = ResourceStats { total: self.entries.len(), ..ResourceStats::default() };
        for entry in self.entries.values() {
            stats.references = stats.references.saturating_add(entry.references);
            match entry.kind {
                ResourceKind::Image => stats.images += 1,
                ResourceKind::Font => stats.fonts += 1,
                ResourceKind::Icon => stats.icons += 1,
                ResourceKind::Texture => stats.textures += 1,
                ResourceKind::Vector => stats.vectors += 1,
            }
            match &entry.state {
                ResourceState::Pending => stats.pending += 1,
                ResourceState::Ready { .. } => stats.ready += 1,
                ResourceState::Failed { .. } => stats.failed += 1,
            }
        }
        stats
    }

    pub fn len(&self) -> usize { self.entries.len() }
    pub fn is_empty(&self) -> bool { self.entries.is_empty() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_requests_share_handle_and_reference_count() {
        let mut registry = ResourceRegistry::new();
        let descriptor = ResourceDescriptor::new("asset://icons/open").unwrap();
        let first = registry.request::<Icon>(descriptor.clone());
        let second = registry.request::<Icon>(descriptor);
        assert!(first.should_load);
        assert!(!second.should_load);
        assert_eq!(first.handle, second.handle);
        assert_eq!(registry.reference_count(first.handle), Ok(2));
        assert!(!registry.release(first.handle).unwrap());
        assert!(registry.release(second.handle).unwrap());
        assert!(registry.is_empty());
    }

    #[test]
    fn variants_and_kinds_do_not_alias() {
        let mut registry = ResourceRegistry::new();
        let base = ResourceDescriptor::new("asset://logo").unwrap();
        let hi_dpi = base.clone().with_variant(ResourceVariant::new(2.0, ColorScheme::Dark).unwrap());
        let image = registry.request::<Image>(base);
        let variant = registry.request::<Image>(hi_dpi);
        let font = registry.request::<Font>(ResourceDescriptor::new("asset://logo").unwrap());
        assert_ne!(image.handle.id(), variant.handle.id());
        assert_ne!(image.handle.id(), font.handle.id());
    }

    #[test]
    fn identifier_allocator_wraps_without_overwriting_live_entries() {
        let mut registry = ResourceRegistry::new();
        let first = registry.request::<Image>(ResourceDescriptor::new("asset://first").unwrap());
        registry.next_id = u64::MAX;
        let last = registry.request::<Icon>(ResourceDescriptor::new("asset://last").unwrap());
        let wrapped = registry.request::<Font>(ResourceDescriptor::new("asset://wrapped").unwrap());

        assert_eq!(last.handle.id(), u64::MAX);
        assert_ne!(wrapped.handle.id(), first.handle.id());
        assert_ne!(wrapped.handle.id(), last.handle.id());
        assert_eq!(registry.descriptor(first.handle).unwrap().source, "asset://first");
        assert_eq!(registry.descriptor(last.handle).unwrap().source, "asset://last");
        assert_eq!(registry.len(), 3);
    }

    #[test]
    fn host_controls_state_transitions() {
        let mut registry = ResourceRegistry::new();
        let request = registry.request::<Image>(ResourceDescriptor::new("file:///tmp/a.png").unwrap());
        assert_eq!(registry.state(request.handle), Ok(&ResourceState::Pending));
        registry.mark_ready(request.handle, 7).unwrap();
        assert_eq!(registry.state(request.handle), Ok(&ResourceState::Ready { revision: 7 }));
        registry.mark_failed(request.handle, "decode failed").unwrap();
        assert_eq!(registry.state(request.handle), Ok(&ResourceState::Failed { message: "decode failed".into() }));
    }

    #[test]
    fn generation_probe_tracks_pending_and_superseded_work() {
        let mut registry = ResourceRegistry::new();
        let request = registry.request::<Image>(ResourceDescriptor::new("asset://probe").unwrap());
        let first = registry.generation(request.handle).unwrap();
        assert!(registry.is_generation_current(request.handle, first).unwrap());

        let second = registry.begin_reload(request.handle).unwrap();
        assert!(!registry.is_generation_current(request.handle, first).unwrap());
        assert!(registry.is_generation_current(request.handle, second).unwrap());

        registry.mark_ready_for_generation(request.handle, second, 1).unwrap();
        assert!(!registry.is_generation_current(request.handle, second).unwrap());
    }

    #[test]
    fn stale_async_completions_cannot_overwrite_a_retry() {
        let mut registry = ResourceRegistry::new();
        let request = registry.request::<Image>(ResourceDescriptor::new("asset://retry").unwrap());
        let first_generation = registry.generation(request.handle).unwrap();
        let second_generation = registry.begin_reload(request.handle).unwrap();
        assert_ne!(first_generation, second_generation);

        assert!(!registry.mark_ready_for_generation(request.handle, first_generation, 10).unwrap());
        assert_eq!(registry.state(request.handle), Ok(&ResourceState::Pending));
        assert!(registry.mark_ready_for_generation(request.handle, second_generation, 11).unwrap());
        assert_eq!(registry.state(request.handle), Ok(&ResourceState::Ready { revision: 11 }));
        assert!(!registry.mark_failed_for_generation(request.handle, first_generation, "late failure").unwrap());
        assert_eq!(registry.state(request.handle), Ok(&ResourceState::Ready { revision: 11 }));
    }

    #[test]
    fn reload_rejects_wrong_resource_kind() {
        let mut registry = ResourceRegistry::new();
        let image = registry.request::<Image>(ResourceDescriptor::new("asset://kind").unwrap());
        let forged = ResourceHandle::<Font>::new(image.handle.id(), image.handle.incarnation);
        assert_eq!(registry.begin_reload(forged), Err(ResourceError::WrongKind));
    }

    #[test]
    fn wrong_kind_and_unknown_handles_are_rejected() {
        let mut registry = ResourceRegistry::new();
        let image = registry.request::<Image>(ResourceDescriptor::new("asset://image").unwrap());
        let forged_font_handle = ResourceHandle::<Font>::new(image.handle.id(), image.handle.incarnation);
        assert_eq!(registry.state(forged_font_handle), Err(ResourceError::WrongKind));
        assert_eq!(registry.state(ResourceHandle::<Image>::new(u64::MAX, 0)), Err(ResourceError::UnknownHandle));
    }

    #[test]
    fn released_handle_cannot_access_a_reused_identifier() {
        let mut registry = ResourceRegistry::new();
        let old = registry.request::<Image>(ResourceDescriptor::new("asset://old").unwrap());
        let old_id = old.handle.id();
        registry.release(old.handle).unwrap();

        // Simulate allocator wraparound to the just-released numeric ID.
        registry.next_id = old_id;
        let fresh = registry.request::<Image>(ResourceDescriptor::new("asset://fresh").unwrap());
        assert_eq!(fresh.handle.id(), old_id);
        assert_ne!(fresh.handle, old.handle);
        assert_eq!(registry.state(old.handle), Err(ResourceError::UnknownHandle));
        assert_eq!(registry.descriptor(old.handle), Err(ResourceError::UnknownHandle));
        assert_eq!(registry.state(fresh.handle), Ok(&ResourceState::Pending));
        assert_eq!(registry.release(old.handle), Err(ResourceError::UnknownHandle));
    }

    #[test]
    fn release_reports_reference_underflow_in_corrupt_state() {
        let mut registry = ResourceRegistry::new();
        let request = registry.request::<Image>(ResourceDescriptor::new("asset://underflow").unwrap());
        registry.entries.get_mut(&request.handle.id()).unwrap().references = 0;
        assert_eq!(registry.release(request.handle), Err(ResourceError::ReferenceUnderflow));
    }

    #[test]
    fn stats_report_kind_state_and_reference_totals() {
        let mut registry = ResourceRegistry::new();
        let image = registry.request::<Image>(ResourceDescriptor::new("asset://stats-image").unwrap());
        let _shared = registry.request::<Image>(ResourceDescriptor::new("asset://stats-image").unwrap());
        registry.mark_ready(image.handle, 1).unwrap();
        let font = registry.request::<Font>(ResourceDescriptor::new("asset://stats-font").unwrap());
        registry.mark_failed(font.handle, "decode failed").unwrap();
        let _icon = registry.request::<Icon>(ResourceDescriptor::new("asset://stats-icon").unwrap());

        assert_eq!(registry.stats(), ResourceStats {
            total: 3, pending: 1, ready: 1, failed: 1, images: 1, fonts: 1,
            icons: 1, textures: 0, vectors: 0, references: 4,
        });
    }

    #[test]
    fn load_tickets_are_invalidated_by_retry_and_completion() {
        let mut registry = ResourceRegistry::new();
        let request = registry.request::<Image>(ResourceDescriptor::new("asset://ticket").unwrap());
        let first = registry.load_token(request.handle).unwrap();
        assert!(registry.is_load_token_current(first).unwrap());

        let second_generation = registry.begin_reload(request.handle).unwrap();
        let second = registry.load_token(request.handle).unwrap();
        assert_ne!(first.generation, second_generation);
        assert!(!registry.is_load_token_current(first).unwrap());
        assert!(registry.is_load_token_current(second).unwrap());
        assert!(registry.complete_load(second, 42).unwrap());
        assert!(!registry.is_load_token_current(second).unwrap());
        assert!(!registry.complete_load(second, 99).unwrap());
        assert!(!registry.fail_load(second, "late duplicate").unwrap());
        assert!(!registry.complete_load(first, 7).unwrap());
        assert_eq!(registry.state(request.handle), Ok(&ResourceState::Ready { revision: 42 }));
    }

    #[test]
    fn validates_source_and_scale() {
        assert_eq!(ResourceDescriptor::new("  ").unwrap_err(), ResourceError::InvalidSource);
        assert_eq!(ResourceVariant::new(f32::NAN, ColorScheme::Any).unwrap_err(), ResourceError::InvalidScale);
        assert_eq!(ResourceVariant::new(9.0, ColorScheme::Any).unwrap_err(), ResourceError::InvalidScale);
    }
}
