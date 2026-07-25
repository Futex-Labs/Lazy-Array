use std::{
    mem::MaybeUninit,
    ops::{Deref, DerefMut, Index, IndexMut},
};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("Error: Overflow")]
    Overflow,
    #[error("Error: Underflow")]
    Underflow,
    #[error("Error: All members of the array must be initialized.")]
    NotInitialized,
}

#[derive(Debug, Clone, Copy)]
/// interesting note: https://users.rust-lang.org/t/unnecessary-performance-penalty-for-mem-maybeuninit/84063
/// adding a lifetime can possibly prevent a stack copy
pub struct Array<T: Copy + Clone, const SIZE: usize = 32> {
    pub(crate) inner: [MaybeUninit<T>; SIZE],
    pub(crate) capacity: usize,
}

impl<T: Copy + Clone, const SIZE: usize> Default for Array<T, SIZE> {
    fn default() -> Self {
        Array::<T, SIZE>::new()
    }
}

impl<T: Copy + Clone, const SIZE: usize> Array<T, SIZE> {
    #[inline]
    pub const fn new() -> Self {
        let inner = [const { MaybeUninit::uninit() }; SIZE];
        let capacity = 0;
        Self { inner, capacity }
    }

    pub const fn size(&self) -> usize {
        SIZE
    }

    pub fn is_empty(&self) -> bool {
        self.capacity == 0
    }

    pub fn len(&self) -> usize {
        self.capacity
    }

    #[inline(always)]
    pub fn is_max_size(&self) -> bool {
        self.capacity == SIZE
    }

    #[inline]
    pub const fn room_left(&self) -> usize {
        SIZE - self.capacity
    }

    pub fn get(&self, index: usize) -> Option<&T> {
        if index >= self.capacity {
            return None;
        }

        Some(unsafe { self.inner.get_unchecked(index).assume_init_ref() })
    }

    pub fn get_mut(&mut self, index: usize) -> Option<&mut T> {
        if index >= self.capacity {
            return None;
        }

        Some(unsafe { self.inner.get_unchecked_mut(index).assume_init_mut() })
    }

    /// Gets an initialized slice of memory from the stack
    pub fn get_slice_init(&self) -> &[T] {
        let slice = unsafe { self.inner.get_unchecked(0..self.capacity) };
        unsafe { slice.assume_init_ref() }
    }

    /// Gets an initialized slice of memory from the stack
    pub fn get_mut_slice_init(&mut self) -> &mut [T] {
        let slice = unsafe { self.inner.get_unchecked_mut(0..self.capacity) };
        unsafe { slice.assume_init_mut() }
    }

    /// Invariant: Developer must guarantee that the buffer will not overflow its bounds.
    /// Failure to uphold this invariant will result in undefined behavior.
    pub unsafe fn push_unchecked(&mut self, value: T) {
        unsafe {
            *self.inner.get_unchecked_mut(self.capacity) = MaybeUninit::new(value);
        }
        self.capacity += 1;
    }

    pub fn push(&mut self, value: T) -> Result<(), Error> {
        if self.capacity >= SIZE {
            Err(Error::Overflow)?;
        }

        unsafe {
            *self.inner.get_unchecked_mut(self.capacity) = MaybeUninit::new(value);
        }

        self.capacity += 1;
        Ok(())
    }

    pub fn pop(&mut self) -> Result<T, Error> {
        if self.capacity == 0 {
            Err(Error::Underflow)?
        }

        let mut res: MaybeUninit<T> = MaybeUninit::uninit();
        // SAFETY:
        // - inner fields are not pub
        // - memory is initialized (see: check above)
        unsafe {
            std::mem::swap(self.inner.get_unchecked_mut(self.capacity - 1), &mut res);
        }

        self.capacity -= 1;

        // SAFETY:
        // - res is initialized because the value contained in the stack
        // originally is now inhabitting the previously uninitialized memory from swap
        Ok(unsafe { res.assume_init() })
    }

    pub unsafe fn pop_unchecked(&mut self) -> T {
        let mut res: MaybeUninit<T> = MaybeUninit::uninit();
        // SAFETY:
        // - inner fields are not pub
        // - memory is initialized (see: check above)
        unsafe {
            std::mem::swap(self.inner.get_unchecked_mut(self.capacity - 1), &mut res);
        }

        self.capacity -= 1;

        // SAFETY:
        // - res is initialized because the value contained in the stack
        // originally is now inhabitting the previously uninitialized memory from swap
        unsafe { res.assume_init() }
    }

    pub fn extend_from_slice(&mut self, src: &[T]) {
        assert!(self.room_left() >= src.len());
        for i in src {
            unsafe {
                self.push_unchecked(*i);
            }
        }
    }

    pub fn as_array_init(self) -> Option<[T; SIZE]> {
        <[T; SIZE]>::try_from(self).ok()
    }
}

impl<T: Copy> Index<usize> for Array<T> {
    type Output = T;

    fn index(&self, index: usize) -> &Self::Output {
        assert!(index < self.len());
        unsafe { self.inner.get_unchecked(index).assume_init_ref() }
    }
}

impl<T: Copy> IndexMut<usize> for Array<T> {
    fn index_mut(&mut self, index: usize) -> &mut Self::Output {
        assert!(index < self.len());
        unsafe { self.inner.get_unchecked_mut(index).assume_init_mut() }
    }
}

impl<T: Copy, const SIZE: usize> Deref for Array<T, SIZE> {
    type Target = [T];

    fn deref(&self) -> &Self::Target {
        self.get_slice_init()
    }
}

impl<T: Copy, const SIZE: usize> DerefMut for Array<T, SIZE> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.get_mut_slice_init()
    }
}

impl<T: Copy, const SIZE: usize> TryFrom<Array<T, SIZE>> for [T; SIZE] {
    type Error = Error;

    fn try_from(value: Array<T, SIZE>) -> Result<Self, Self::Error> {
        if value.capacity < SIZE {
            return Err(Error::NotInitialized);
        }

        unsafe { Ok(value.inner.as_ptr().cast::<[T; SIZE]>().read()) }
    }
}

#[cfg(test)]
pub mod test {
    use super::*;

    #[test]
    fn room_left() {
        let mut stack: Array<u32> = Array::new();
        assert_eq!(stack.room_left(), stack.inner.len());
        unsafe { stack.push_unchecked(42) };
        assert_eq!(stack.room_left(), stack.inner.len() - 1);
        assert!(stack.pop().is_ok_and(|e| e.eq(&42)));
    }

    #[test]
    fn overflow() {
        let mut stack: Array<u32> = Array::new();
        for _ in 0..stack.inner.len() {
            stack.push(0).expect("Waddafuq");
        }
        assert!(stack.push(0).is_err());
    }

    #[test]
    fn underflow() {
        let mut stack: Array<u32> = Array::new();
        assert!(stack.pop().is_err());
    }

    #[test]
    fn pop() {
        let mut stack: Array<u32> = Array::new();
        stack
            .push(42)
            .expect("Failed to push onto an empty stack :(");
        assert!(stack.pop().is_ok_and(|e| e.eq(&42)));
    }

    #[test]
    fn push() {
        let mut stack: Array<u32> = Array::new();
        stack
            .push(42)
            .expect("Failed to push onto an empty stack :(");
        assert!(
            stack
                .inner
                .get(0)
                .is_some_and(|v| unsafe { v.assume_init().eq(&42) })
        );
    }

    #[test]
    fn push_unchecked() {
        let mut stack: Array<u32> = Array::new();
        unsafe { stack.push_unchecked(42) }
        assert!(
            stack
                .inner
                .get(0)
                .is_some_and(|v| unsafe { v.assume_init().eq(&42) })
        );
    }
}
