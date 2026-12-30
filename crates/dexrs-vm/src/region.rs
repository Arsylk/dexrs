//! Session-scoped shared direct-buffer region metadata for `dexrs-vm` ↔ native bridges.
//!
//! Only attached inside [`SandboxState`](crate::sandbox::SandboxState); `PureFold` never touches
//! this module.

use std::collections::BTreeMap;

use crate::refusal::{Reason, Refusal};
use crate::value::ObjId;

/// Maximum number of concurrent bridged direct-buffer regions per session.
pub const MAX_BRIDGE_REGIONS: usize = 256;
/// Maximum cumulative bytes tracked across all bridged direct-buffer regions per session.
pub const MAX_BRIDGE_REGION_BYTES: usize = 128 * 1024 * 1024;

/// Opaque session-scoped identifier matching `runidbg::jni::region::RegionRegistry`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RegionId(pub u32);

/// Which side originally allocated the underlying memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegionOwner {
    /// Allocated by Java (`ByteBuffer.allocateDirect` or `FileChannel.map`).
    Vm,
    /// Allocated by native code (`NewDirectByteBuffer`).
    Native,
}

/// Backing semantics of a region inside the sandbox VM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegionBacking {
    /// Anonymous direct byte buffer.
    DirectBytes,
    /// `FileChannel.map(MapMode.READ_WRITE)` backed by a file inside `SandboxVfs`.
    MappedFile {
        /// Normalized VFS path.
        path: String,
        /// Starting byte offset inside the file.
        file_offset: u64,
    },
}

/// One live (or detached) bridged direct-buffer region tracked by [`RegionTable`].
#[derive(Debug, Clone)]
pub struct RegionEntry {
    /// Region identifier (VM IDs start at 1; native IDs start at `0x8000_0000`).
    pub id: u32,
    /// Allocation owner.
    pub owner: RegionOwner,
    /// Backing Java `byte[]` `ObjId` holding the authoritative VM copy.
    pub backing_array: ObjId,
    /// Total byte length of the region.
    pub len: usize,
    /// Whether this region is read-only from Java's perspective.
    pub read_only: bool,
    /// Set once native unmaps or invalidates the underlying address range.
    pub detached: bool,
    /// Monotonic generation bumped on every Java mutation.
    pub generation: u64,
    /// Generation last flushed to the native bridge.
    pub synced_generation: u64,
    /// Coalesced byte ranges `[start, end)` dirtied by Java since last bridge flush.
    pub dirty_ranges: Vec<(usize, usize)>,
    /// Whether the native side has already mapped/bound this region.
    pub bound_on_native: bool,
    /// Whether this region has been exported across the JNI bridge (false for unexported
    /// `FileChannel.map(READ_WRITE)` buffers so they never consume `BRIDGE_REGION_BASE` slots).
    pub jni_exported: bool,
    /// Direct buffer or mapped-file backing metadata.
    pub backing: RegionBacking,
    /// Generation last flushed back to `SandboxVfs` (for `MappedFile` regions).
    pub vfs_synced_generation: u64,
}

/// Dirty Java→Native region update emitted by `JniVmView::take_dirty_regions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirtyRegionSpan {
    /// Region identifier.
    pub id: u32,
    /// Full region length in bytes.
    pub len: usize,
    /// Whether the region is read-only on the Java side.
    pub read_only: bool,
    /// True when the native side has not yet bound this region.
    pub is_new: bool,
    /// Coalesced `(offset, bytes)` spans to copy into the native region.
    pub spans: Vec<(usize, Vec<u8>)>,
}

/// Dirty Native→Java region update applied by `JniVmView::apply_region_deltas`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeRegionDelta {
    /// Region identifier.
    pub id: u32,
    /// True when native unmapped or lost the backing range.
    pub detached: bool,
    /// Coalesced `(offset, bytes)` spans modified by native code.
    pub spans: Vec<(usize, Vec<u8>)>,
}

/// Deterministic session table of bridged direct-buffer regions.
#[derive(Debug, Clone)]
pub struct RegionTable {
    /// Incremented on every `reset()` (e.g. `dex.reloadStage2()`) to fence stale IDs.
    pub session_epoch: u32,
    next_vm_id: u32,
    total_bytes: usize,
    entries: BTreeMap<u32, RegionEntry>,
    array_to_region: BTreeMap<ObjId, u32>,
    native_region_to_buf: BTreeMap<u32, ObjId>,
}

impl Default for RegionTable {
    fn default() -> Self {
        Self::new()
    }
}

impl RegionTable {
    /// Creates an empty table starting at `session_epoch = 0` and VM ID 1.
    #[must_use]
    pub fn new() -> Self {
        Self {
            session_epoch: 0,
            next_vm_id: 1,
            total_bytes: 0,
            entries: BTreeMap::new(),
            array_to_region: BTreeMap::new(),
            native_region_to_buf: BTreeMap::new(),
        }
    }

    /// Whether no regions are currently tracked.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Looks up a region ID by its backing `byte[]` `ObjId`.
    #[must_use]
    pub fn lookup_by_array(&self, backing_array: ObjId) -> Option<u32> {
        self.array_to_region.get(&backing_array).copied()
    }

    /// Looks up the canonical full-range Java buffer `ObjId` for a native region.
    #[must_use]
    pub fn lookup_native_buf(&self, id: u32) -> Option<ObjId> {
        self.native_region_to_buf.get(&id).copied()
    }

    /// Records the canonical full-range Java buffer `ObjId` for a native region.
    pub fn set_native_buf(&mut self, id: u32, buf_id: ObjId) {
        self.native_region_to_buf.insert(id, buf_id);
    }

    /// Looks up a region entry by ID.
    #[must_use]
    pub fn get(&self, id: u32) -> Option<&RegionEntry> {
        self.entries.get(&id)
    }

    /// Looks up a mutable region entry by ID.
    pub fn get_mut(&mut self, id: u32) -> Option<&mut RegionEntry> {
        self.entries.get_mut(&id)
    }

    /// Iterates over all entries in deterministic `id` order.
    pub fn iter(&self) -> impl Iterator<Item = (&u32, &RegionEntry)> {
        self.entries.iter()
    }

    /// Iterates mutably over all entries in deterministic `id` order.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&u32, &mut RegionEntry)> {
        self.entries.iter_mut()
    }

    /// Binds a Java-owned backing `byte[]` to a VM region ID (idempotent on `backing_array`).
    pub fn bind_vm_array(
        &mut self,
        backing_array: ObjId,
        len: usize,
        read_only: bool,
        backing: RegionBacking,
    ) -> Result<u32, Refusal> {
        if let Some(&existing) = self.array_to_region.get(&backing_array) {
            return Ok(existing);
        }
        if self.entries.len() >= MAX_BRIDGE_REGIONS {
            return Err(Refusal::new(
                Reason::Budget,
                "bridge region count limit exceeded",
            ));
        }
        let new_total = self
            .total_bytes
            .checked_add(len)
            .filter(|&t| t <= MAX_BRIDGE_REGION_BYTES)
            .ok_or_else(|| Refusal::new(Reason::Budget, "bridge region byte limit exceeded"))?;
        let id = self.next_vm_id;
        self.next_vm_id = self.next_vm_id.saturating_add(1);
        let initial_dirty = if len > 0 { vec![(0, len)] } else { Vec::new() };
        self.entries.insert(
            id,
            RegionEntry {
                id,
                owner: RegionOwner::Vm,
                backing_array,
                len,
                read_only,
                detached: false,
                generation: 1,
                synced_generation: 0,
                dirty_ranges: initial_dirty,
                bound_on_native: false,
                jni_exported: matches!(backing, RegionBacking::DirectBytes),
                backing,
                vfs_synced_generation: 1,
            },
        );
        self.array_to_region.insert(backing_array, id);
        self.total_bytes = new_total;
        Ok(id)
    }

    /// Registers a native-allocated `NewDirectByteBuffer` region with its Java mirror `byte[]`.
    pub fn register_native_region(
        &mut self,
        id: u32,
        backing_array: ObjId,
        view_obj_id: Option<ObjId>,
        len: usize,
    ) -> Result<(), Refusal> {
        if let Some(existing) = self.entries.get(&id) {
            if let Some(buf) = view_obj_id {
                self.native_region_to_buf.entry(id).or_insert(buf);
            }
            let _ = existing;
            return Ok(());
        }
        if self.entries.len() >= MAX_BRIDGE_REGIONS {
            return Err(Refusal::new(
                Reason::Budget,
                "bridge region count limit exceeded",
            ));
        }
        let new_total = self
            .total_bytes
            .checked_add(len)
            .filter(|&t| t <= MAX_BRIDGE_REGION_BYTES)
            .ok_or_else(|| Refusal::new(Reason::Budget, "bridge region byte limit exceeded"))?;
        self.entries.insert(
            id,
            RegionEntry {
                id,
                owner: RegionOwner::Native,
                backing_array,
                len,
                read_only: false,
                detached: false,
                generation: 0,
                synced_generation: 0,
                dirty_ranges: Vec::new(),
                bound_on_native: true,
                jni_exported: true,
                backing: RegionBacking::DirectBytes,
                vfs_synced_generation: 0,
            },
        );
        self.array_to_region.insert(backing_array, id);
        if let Some(buf) = view_obj_id {
            self.native_region_to_buf.insert(id, buf);
        }
        self.total_bytes = new_total;
        Ok(())
    }

    /// Marks byte range `[off, off + len)` of `backing_array`'s region dirty, coalescing ranges.
    pub fn mark_dirty_range(&mut self, backing_array: ObjId, off: usize, len: usize) {
        if len == 0 {
            return;
        }
        let Some(&id) = self.array_to_region.get(&backing_array) else {
            return;
        };
        let Some(entry) = self.entries.get_mut(&id) else {
            return;
        };
        if entry.detached || entry.len == 0 {
            return;
        }
        let start = off.min(entry.len);
        let end = off.saturating_add(len).min(entry.len);
        if start >= end {
            return;
        }
        insert_and_coalesce(&mut entry.dirty_ranges, start, end);
        entry.generation = entry.generation.saturating_add(1);
    }

    /// Marks the entire range `[0, entry.len)` dirty (used when raw `.array()` writes bypass
    /// `Buffer` byte-range helpers).
    pub fn mark_dirty_full(&mut self, backing_array: ObjId) {
        let Some(&id) = self.array_to_region.get(&backing_array) else {
            return;
        };
        let Some(entry) = self.entries.get_mut(&id) else {
            return;
        };
        if entry.detached || entry.len == 0 {
            return;
        }
        entry.dirty_ranges.clear();
        entry.dirty_ranges.push((0, entry.len));
        entry.generation = entry.generation.saturating_add(1);
    }

    /// Marks `id` as exported across the JNI bridge so `take_dirty_regions` syncs it.
    pub fn mark_jni_exported(&mut self, id: u32) {
        if let Some(entry) = self.entries.get_mut(&id) {
            if !entry.jni_exported {
                entry.jni_exported = true;
                entry.bound_on_native = false;
                if entry.len > 0 {
                    entry.dirty_ranges.clear();
                    entry.dirty_ranges.push((0, entry.len));
                }
                entry.generation = entry.generation.saturating_add(1);
                entry.vfs_synced_generation = entry.generation;
            }
        }
    }

    /// Marks `id` detached after native unmapped or lost its backing memory.
    pub fn mark_detached(&mut self, id: u32) {
        if let Some(entry) = self.entries.get_mut(&id) {
            entry.detached = true;
            entry.dirty_ranges.clear();
        }
    }

    /// Resets all regions and bumps `session_epoch` (called on `dex.reloadStage2()`).
    pub fn reset(&mut self) {
        self.entries.clear();
        self.array_to_region.clear();
        self.native_region_to_buf.clear();
        self.total_bytes = 0;
        self.next_vm_id = 1;
        self.session_epoch = self.session_epoch.wrapping_add(1);
    }
}

fn insert_and_coalesce(ranges: &mut Vec<(usize, usize)>, start: usize, end: usize) {
    ranges.push((start, end));
    ranges.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(ranges.len());
    for (s, e) in ranges.drain(..) {
        if let Some(last) = merged.last_mut() {
            if s <= last.1 {
                last.1 = last.1.max(e);
                continue;
            }
        }
        merged.push((s, e));
    }
    *ranges = merged;
}
