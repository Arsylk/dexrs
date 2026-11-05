//! The hash table behind the interners.
//!
//! [`IdTable`] stores only ids; the keys live in the interner's own arenas
//! and are compared through a callback, so a key is stored once and can be
//! looked up by a borrowed form (a byte slice, a parameter list) without
//! building an owned key. Open addressing with linear probing over a
//! power-of-two array of `u64` slots, each holding the upper 32 bits of the
//! key's hash and the id plus one (zero marks an empty slot). The load
//! factor stays at or below 3/4, so every probe sequence ends at an empty
//! slot.
//!
//! [`Hasher`] hashes keys made of ids and bytes with the standard library's
//! keyed SipHash-1-3, under keys drawn at random for each interner. Which
//! keys collide therefore depends on secret per-process keys, so input
//! crafted to collide (hash flooding) cannot be written without them: a DEX
//! file of strings that collide for one key spreads out under another. The
//! multiply-and-rotate hashes (`FxHash` and the like) have collisions that
//! hold for every seed, because flipping the top bit of one word and a
//! low bit of the next cancels out whatever the state is.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, DefaultHasher, Hasher as _};

/// The keys of one interner's hashes, drawn at random.
#[derive(Clone, Debug)]
pub(crate) struct HashKeys(RandomState);

impl HashKeys {
    /// Fresh random keys, from the standard library's per-process keys.
    pub(crate) fn random() -> Self {
        Self(RandomState::new())
    }
}

/// A keyed hasher for keys made of 32-bit ids and byte strings.
#[derive(Clone, Debug)]
pub(crate) struct Hasher {
    state: DefaultHasher,
}

impl Hasher {
    /// Starts a hash under `keys`.
    #[inline]
    pub(crate) fn new(keys: &HashKeys) -> Self {
        Self {
            state: keys.0.build_hasher(),
        }
    }

    /// Mixes one 64-bit word into the state.
    #[inline]
    pub(crate) fn word(&mut self, w: u64) {
        self.state.write_u64(w);
    }

    /// Mixes one id into the state.
    #[inline]
    pub(crate) fn id(&mut self, id: u32) {
        self.state.write_u32(id);
    }

    /// Mixes a byte string (and its length) into the state.
    #[inline]
    pub(crate) fn bytes(&mut self, bytes: &[u8]) {
        self.state.write(bytes);
        self.state.write_usize(bytes.len());
    }

    /// The final hash. [`IdTable`] uses its upper 32 bits.
    #[inline]
    pub(crate) fn finish(&self) -> u64 {
        self.state.finish()
    }
}

/// An open-addressing table of ids, see the module documentation.
#[derive(Clone, Default)]
pub(crate) struct IdTable {
    slots: Vec<u64>,
    len: usize,
}

impl std::fmt::Debug for IdTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IdTable")
            .field("len", &self.len)
            .field("capacity", &self.slots.len())
            .finish()
    }
}

#[inline]
const fn tag_of(hash: u64) -> u32 {
    (hash >> 32) as u32
}

impl IdTable {
    /// An empty table with room for `n` ids before it grows.
    pub(crate) fn with_capacity(n: usize) -> Self {
        let mut t = Self::default();
        if n > 0 {
            let want = n.saturating_mul(4) / 3 + 1;
            t.slots = vec![0; want.next_power_of_two().max(16)];
        }
        t
    }

    /// Number of ids stored.
    pub(crate) const fn len(&self) -> usize {
        self.len
    }

    /// Bytes held by the slot array.
    pub(crate) fn heap_bytes(&self) -> usize {
        self.slots.capacity() * std::mem::size_of::<u64>()
    }

    /// The id whose key has `hash` and for which `eq` holds.
    #[inline]
    pub(crate) fn find(&self, hash: u64, mut eq: impl FnMut(u32) -> bool) -> Option<u32> {
        let mask = self.slots.len().checked_sub(1)?;
        let tag = tag_of(hash);
        let mut pos = tag as usize & mask;
        // The load factor guarantees an empty slot; the bound only makes that explicit.
        for _ in 0..self.slots.len() {
            let slot = *self.slots.get(pos)?;
            if slot == 0 {
                return None;
            }
            if tag_of(slot) == tag {
                let id = (slot as u32).wrapping_sub(1);
                if eq(id) {
                    return Some(id);
                }
            }
            pos = (pos + 1) & mask;
        }
        None
    }

    /// Stores `id` under `hash`. The caller has checked that no equal key is
    /// stored and that `id < u32::MAX`.
    pub(crate) fn insert(&mut self, hash: u64, id: u32) {
        if (self.len + 1).saturating_mul(4) > self.slots.len().saturating_mul(3) {
            self.grow();
        }
        Self::place(&mut self.slots, tag_of(hash), id);
        self.len += 1;
    }

    fn place(slots: &mut [u64], tag: u32, id: u32) {
        let Some(mask) = slots.len().checked_sub(1) else {
            return;
        };
        let value = (u64::from(tag) << 32) | u64::from(id.wrapping_add(1));
        let mut pos = tag as usize & mask;
        for _ in 0..slots.len() {
            match slots.get_mut(pos) {
                Some(slot) if *slot == 0 => {
                    *slot = value;
                    return;
                }
                Some(_) => pos = (pos + 1) & mask,
                None => return,
            }
        }
    }

    /// The longest distance of a stored id from the slot its tag names: the
    /// number of slots the slowest successful `find` walks past.
    #[cfg(test)]
    pub(crate) fn longest_probe(&self) -> usize {
        let mask = self.slots.len().saturating_sub(1);
        self.slots
            .iter()
            .enumerate()
            .filter(|&(_, &slot)| slot != 0)
            .map(|(pos, &slot)| pos.wrapping_sub(tag_of(slot) as usize) & mask)
            .max()
            .unwrap_or(0)
    }

    fn grow(&mut self) {
        let cap = (self.slots.len() * 2).max(16);
        let old = std::mem::replace(&mut self.slots, vec![0; cap]);
        for slot in old {
            if slot != 0 {
                Self::place(&mut self.slots, tag_of(slot), (slot as u32).wrapping_sub(1));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash_of(keys: &HashKeys, bytes: &[u8]) -> u64 {
        let mut h = Hasher::new(keys);
        h.bytes(bytes);
        h.finish()
    }

    #[test]
    fn finds_what_was_inserted_and_nothing_else() {
        let keys: Vec<String> = (0..5000).map(|i| format!("key{i}")).collect();
        let seed = HashKeys::random();
        let mut t = IdTable::default();
        for (i, k) in keys.iter().enumerate() {
            let h = hash_of(&seed, k.as_bytes());
            assert_eq!(t.find(h, |id| keys[id as usize] == *k), None);
            t.insert(h, i as u32);
        }
        assert_eq!(t.len(), keys.len());
        for (i, k) in keys.iter().enumerate() {
            let h = hash_of(&seed, k.as_bytes());
            assert_eq!(t.find(h, |id| keys[id as usize] == *k), Some(i as u32));
        }
        let h = hash_of(&seed, b"missing");
        assert_eq!(t.find(h, |id| keys[id as usize] == "missing"), None);
        assert!(t.heap_bytes() >= keys.len() * 8);
    }

    #[test]
    fn colliding_tags_are_told_apart_by_the_key() {
        // Every key has the same hash: the table degrades to a list but stays correct.
        let mut t = IdTable::with_capacity(4);
        for id in 0..100u32 {
            assert_eq!(t.find(7 << 32, |other| other == id), None);
            t.insert(7 << 32, id);
        }
        for id in 0..100u32 {
            assert_eq!(t.find(7 << 32, |other| other == id), Some(id));
        }
    }

    #[test]
    fn an_empty_table_finds_nothing() {
        let t = IdTable::default();
        assert_eq!(t.find(0, |_| true), None);
        assert_eq!(t.len(), 0);
    }

    #[test]
    fn keys_change_the_hash_and_lengths_are_mixed() {
        let (one, two) = (HashKeys::random(), HashKeys::random());
        assert_ne!(hash_of(&one, b"abc"), hash_of(&two, b"abc"));
        assert_eq!(hash_of(&one, b"abc"), hash_of(&one.clone(), b"abc"));
        assert_ne!(hash_of(&one, b""), hash_of(&one, b"\0"));
        assert_ne!(hash_of(&one, b"abcdefgh"), hash_of(&one, b"abcdefgh\0"));
        let mut a = Hasher::new(&one);
        a.id(1);
        a.id(2);
        let mut b = Hasher::new(&one);
        b.id(2);
        b.id(1);
        assert_ne!(a.finish(), b.finish());
    }

    /// The flooding family of the review: string `i` is `blocks` blocks of
    /// 16 bytes, and block `b` flips bit 7 of byte 7 and bit 4 of byte 8
    /// when bit `b` of `i` is set.
    fn flooding_family(blocks: u32) -> Vec<Vec<u8>> {
        (0..1u32 << blocks)
            .map(|i| {
                let mut s = vec![b'a'; 16 * blocks as usize];
                for b in 0..blocks as usize {
                    if i >> b & 1 != 0 {
                        s[16 * b + 7] ^= 0x80;
                        s[16 * b + 8] ^= 0x10;
                    }
                }
                s
            })
            .collect()
    }

    /// The word step of the hash this table used before: a rotate, an xor
    /// and a multiplication by an odd constant, from any seed.
    fn rotate_xor_multiply(seed: u64, bytes: &[u8]) -> u64 {
        let mut state = seed;
        for chunk in bytes.chunks(8) {
            let mut w = [0u8; 8];
            w[..chunk.len()].copy_from_slice(chunk);
            state =
                (state.rotate_left(5) ^ u64::from_le_bytes(w)).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
        state
    }

    #[test]
    fn crafted_collisions_spread_out() {
        let family = flooding_family(12);
        // The family is a real attack on a rotate-xor-multiply hash: every
        // member collides with every other, whatever the seed.
        for seed in [0, 1, 0x1234_5678_9abc_def0] {
            let first = rotate_xor_multiply(seed, &family[0]);
            assert!(family.iter().all(|s| rotate_xor_multiply(seed, s) == first));
        }
        // Under keyed SipHash the 4096 members get distinct table tags (a
        // birthday collision among them has a probability of about 0.2%).
        let keys = HashKeys::random();
        let mut tags: Vec<u32> = family.iter().map(|s| tag_of(hash_of(&keys, s))).collect();
        tags.sort_unstable();
        tags.dedup();
        assert!(
            tags.len() >= family.len() - 2,
            "{} distinct tags",
            tags.len()
        );
        // And the table finds each of them after a short probe.
        let mut t = IdTable::default();
        for (i, s) in family.iter().enumerate() {
            t.insert(hash_of(&keys, s), i as u32);
        }
        assert!(t.longest_probe() < 64, "probe of {}", t.longest_probe());
    }
}
