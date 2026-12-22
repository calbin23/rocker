//! Large zero-initialised arrays shared between threads.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// Types without padding for which any bytes are a valid value.
///
/// # Safety
/// Both of these must hold.
pub unsafe trait Plain: Copy + 'static {}
unsafe impl Plain for u8 {}
unsafe impl Plain for u16 {}
unsafe impl Plain for u32 {}
unsafe impl Plain for f32 {}

pub fn as_bytes<T: Plain>(values: &[T]) -> &[u8] {
    // SAFETY: guaranteed by `Plain`.
    unsafe { std::slice::from_raw_parts(values.as_ptr().cast(), size_of_val(values)) }
}

pub fn as_bytes_mut<T: Plain>(values: &mut [T]) -> &mut [u8] {
    // SAFETY: guaranteed by `Plain`.
    unsafe { std::slice::from_raw_parts_mut(values.as_mut_ptr().cast(), size_of_val(values)) }
}

/// Copies values out of bytes that need not be aligned.
pub fn from_bytes<T: Plain + Default>(bytes: &[u8]) -> Vec<T> {
    let mut values = vec![T::default(); bytes.len() / size_of::<T>()];
    let len = size_of_val(&values[..]);
    as_bytes_mut(&mut values).copy_from_slice(&bytes[..len]);
    values
}

/// A table that many tasks write to at once, each to its own subtree and board.
pub struct Table<T> {
    // `UnsafeCell` semantics are provided by handing out raw pointers only.
    ptr: *mut T,
    len: usize,
    _map: memmap2::MmapMut,
}

// SAFETY: access goes through raw pointers whose users guarantee disjoint writes.
unsafe impl<T: Send> Send for Table<T> {}
unsafe impl<T: Send> Sync for Table<T> {}

impl<T: Copy> Table<T> {
    /// A zero-filled table. Memory is only committed when first touched: in steps of 2 MiB
    /// with `huge_pages` (fewer page faults and address-translation misses), else 4 KiB.
    pub fn zeroed(len: usize, huge_pages: bool) -> Result<Table<T>, String> {
        let bytes = (len * size_of::<T>()).max(1);
        let mut map = memmap2::MmapOptions::new()
            .len(bytes)
            .map_anon()
            .map_err(|e| format!("cannot reserve {:.2} GiB: {e}", bytes as f64 / (1u64 << 30) as f64))?;
        // Purely an optimisation, so failure is fine.
        #[cfg(target_os = "linux")]
        if huge_pages {
            let _ = map.advise(memmap2::Advice::HugePage);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = huge_pages;
        Ok(Table { ptr: map.as_mut_ptr().cast(), len, _map: map })
    }

    pub fn as_ptr(&self) -> *mut T {
        self.ptr
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn as_slice(&self) -> &[T] {
        // SAFETY: the mapping holds `len` initialised (zeroed or written) values, and shared
        // slices are only taken while no pass is running.
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }

    pub fn as_mut_slice(&mut self) -> &mut [T] {
        // SAFETY: as above, and `&mut self` excludes other users.
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

/// A number that several threads read and write at any time. Updates are not atomic as a whole:
/// if two threads add to the same number at the very same moment, one addition gets lost. That
/// is rare and unbiased, while avoiding it would cost more than it is worth.
#[derive(Clone, Copy)]
pub struct Racy(*mut f32);

impl Racy {
    /// # Safety
    /// `at` must stay valid for reads and writes, and must only be accessed through `Racy` as
    /// long as other threads may use it.
    #[inline(always)]
    pub unsafe fn new(at: *mut f32) -> Racy {
        Racy(at)
    }

    #[inline(always)]
    fn cell(&self) -> &AtomicU32 {
        // SAFETY: guaranteed by `new`; the types have the same size and alignment.
        unsafe { AtomicU32::from_ptr(self.0.cast()) }
    }

    #[inline(always)]
    pub fn get(self) -> f32 {
        f32::from_bits(self.cell().load(Relaxed))
    }

    #[inline(always)]
    pub fn set(self, x: f32) {
        self.cell().store(x.to_bits(), Relaxed)
    }
}
