#![no_std]

//!# FxArray: a stack based buffer that permits lazy initialization.
//!
//!  Initializing a large stack allocation can be costly or just inconvenient. FxArray allows
//!  a stack allocated buffer to be lazily initialized. FxArray is particularly useful if you
//!  want similar ergonomics to alloc::vec::Vec without allocating memory on the heap. This crate
//!  has no dependencies, not even the standard library.
//!
//!  The main difference between fx_array::Array and alloc::vec::Vec is that this stack allocation
//!  cannot grow like it's heap-based counterpart. Moreover, unlike Vec, `Array::push(..)` returns Result<(), Error>.
//!  This is because the array has a bounded capacity & the upper limit of stack memory is much smaller than the heap's,
//!
//!  When T is Copy, Array is also Copy. Likewise, when T is Clone, Array will only be clonable.
//!
//!  ```rust
//!  use fx_array::{Array, array, FxArray};
//!
//!  // The default size is 32, the capcity can be changed
//!  // by adding or changing the const generic. For example,
//!  // changing the capacity to 300 would look as follows:
//!  let mut array: Array<i32, 300> = Array::new();
//!
//!  // You can push to the array if it has enough room.
//!  array.push(2).unwrap();
//!  array.push(3).unwrap();
//!  let popped = array.pop();
//!
//!  assert!(popped.is_ok_and(|e| e.eq(&3)));
//!  assert_eq!(array.len(), 1);
//!
//!  array[0] = 1;
//!  assert!(array.get(0).is_some_and(|e| e.eq(&1)));
//!
//!  // This library also offers a shorthand for (partially) initialized arrays.
//!  // Usage of this macro will force the developer to declare the size
//!  // of the array as it cannot be inferred from usage.
//!  let example: Array<_, 10> = array![1, 2, 3];
//!
//!  ```

use core::{
    fmt::{Display, Formatter},
    hash::Hash,
    mem::MaybeUninit,
    ops::{Deref, DerefMut, Index, IndexMut},
    ptr,
};

/// This is shorthand for a partially initialized array.
/// An array size must be annotated in the type declaration.
/// ```rust
/// use fx_array::{array, Array, FxArray};
///
/// let my_array: Array<_, 10> = array!["a", "b", "c"];
/// ```
#[macro_export]
macro_rules! array {
    ($($e:expr),+) => {
        {
            let mut array = Array::new();
            $(
                array.push($e).expect("You attempted to write out of the buffer's bounds.");
            )+
            array
        }
    };
}

/// This is shorthand for a partially initialized array.
/// An array size must be annotated in the type declaration.
/// ```rust
/// use fx_array::{h_array, HArray, FxArray};
///
/// let my_array: HArray<_, 10> = h_array!["a", "b", "c"];
/// ```
#[macro_export]
macro_rules! h_array {
    ($($e:expr),+) => {
        {
            let mut array = HArray::new();
            $(
                array.push($e).expect("You attempted to write out of the buffer's bounds.");
            )+
            array
        }
    };
}

#[derive(Debug)]
pub struct HArray<T, const SIZE: usize = 32> {
    pub(crate) inner: [MaybeUninit<T>; SIZE],
    pub(crate) capacity: usize,
}

impl<T: Clone, const SIZE: usize> Clone for HArray<T, SIZE> {
    fn clone(&self) -> Self {
        let mut new: HArray<T, SIZE> = HArray::new();
        new.clone_from_slice(&self.get_slice());
        new
    }
}

impl<T: Clone, const SIZE: usize> FxArrayClone<T, SIZE> for HArray<T, SIZE> {}
impl<T, const SIZE: usize> Drop for HArray<T, SIZE> {
    fn drop(&mut self) {
        if core::mem::needs_drop::<T>() {
            for i in 0..self.capacity {
                unsafe { self.inner[i].assume_init_drop() };
            }
        }
    }
}

#[derive(Debug)]
pub struct Array<T, const SIZE: usize = 32> {
    pub(crate) inner: [MaybeUninit<T>; SIZE],
    pub(crate) capacity: usize,
}

impl<T: Copy, const SIZE: usize> Clone for Array<T, SIZE> {
    fn clone(&self) -> Self {
        let mut new: Array<T, SIZE> = Array::new();
        new.copy_from_slice(&self.get_slice());
        new
    }
}

impl<T, const SIZE: usize> Default for Array<T, SIZE> {
    fn default() -> Self {
        Array::<T, SIZE>::new()
    }
}

impl<T: Copy, const SIZE: usize> Copy for Array<T, SIZE> {}
impl<T: Copy, const SIZE: usize> FxArrayCopy<T, SIZE> for Array<T, SIZE> {}

trait FxArrayClone<T: Clone, const SIZE: usize>: FxArray<T, SIZE> {
    /// Extends the buffer from a slice, but panics if there is not enough room.
    fn clone_from_slice(&mut self, src: &[T]) {
        assert!(self.room_left() >= src.len());
        for i in src.into_iter() {
            unsafe {
                self.push_unchecked(i.clone());
            }
        }
    }
}

trait FxArrayCopy<T: Copy, const SIZE: usize>: FxArray<T, SIZE> {
    /// Extends the buffer from a slice, but panics if there is not enough room.
    fn copy_from_slice(&mut self, src: &[T]) {
        assert!(self.room_left() >= src.len());
        let capacity = *self.capacity();
        let inner = self.inner_mut()[capacity..].as_mut_ptr() as *mut T;
        unsafe {
            ptr::copy_nonoverlapping(src.as_ptr(), inner, src.len());
        }
        *self.capacity_mut() += src.len();
    }
}

pub trait FxArray<T, const SIZE: usize> {
    fn new() -> Self;
    fn capacity(&self) -> &usize;
    fn capacity_mut(&mut self) -> &mut usize;
    fn inner_mut(&mut self) -> &mut [MaybeUninit<T>];
    fn get_inner(&self) -> &[MaybeUninit<T>];

    /// This is the overall size that the array can store.
    fn size(&self) -> usize {
        SIZE
    }

    /// This is true when the buffer is fully uninitialized.
    fn is_empty(&self) -> bool {
        self.capacity() == &0
    }

    /// The total number of elements currently stored.
    fn len(&self) -> usize {
        *self.capacity()
    }

    /// This is true when the buffer is at capacity.
    #[inline(always)]
    fn is_max_size(&self) -> bool {
        self.capacity() == &SIZE
    }

    /// Returns the amount of room left in the buffer.
    #[inline]
    fn room_left(&self) -> usize {
        SIZE - self.capacity()
    }

    /// Returns a reference an element in the buffer;
    /// None if `index` is out of bounds.
    fn get(&self, index: usize) -> Option<&T> {
        if &index >= self.capacity() {
            return None;
        }

        Some(unsafe { self.get_inner().get_unchecked(index).assume_init_ref() })
    }

    /// Returns a mutable reference an element in the buffer;
    /// None if `index` is out of bounds.
    fn get_mut(&mut self, index: usize) -> Option<&mut T> {
        if &index >= self.capacity() {
            return None;
        }

        Some(unsafe { self.inner_mut().get_unchecked_mut(index).assume_init_mut() })
    }

    /// Gets an initialized slice of memory from the buffer.
    fn get_slice(&self) -> &[T] {
        let slice = unsafe { self.get_inner().get_unchecked(0..*self.capacity()) };
        unsafe { slice.assume_init_ref() }
    }

    /// Gets an initialized slice of memory from the buffer.
    fn get_mut_slice(&mut self) -> &mut [T] {
        let capacity = *self.capacity();
        unsafe {
            let slice = self.inner_mut().get_unchecked_mut(0..capacity);
            slice.assume_init_mut()
        }
    }

    /// Appends T to the buffer.
    ///
    /// Safety:
    ///
    /// The developer must guarantee that the buffer will not overflow its bounds.
    /// Failure to uphold this invariant will result in undefined behavior.
    unsafe fn push_unchecked(&mut self, value: T) {
        let capacity = *self.capacity();
        unsafe {
            *self.inner_mut().get_unchecked_mut(capacity) = MaybeUninit::new(value);
        }
        *self.capacity_mut() += 1;
    }

    /// Appends T to the buffer. Returns Error::Overflow if there is not enough room.
    fn push(&mut self, value: T) -> Result<(), Error> {
        if self.capacity() >= &SIZE {
            Err(Error::Overflow)?;
        }

        unsafe { self.push_unchecked(value) }
        Ok(())
    }

    /// Removes the last element in the buffer and returns it.
    /// Returns Error::Underflow if there are no elements left.
    fn pop(&mut self) -> Result<T, Error> {
        if self.capacity() == &0 {
            Err(Error::Underflow)?
        }

        Ok(unsafe { self.pop_unchecked() })
    }

    /// Removes the last element in the buffer and returns it.
    ///
    /// Safety:
    ///
    /// There must be at least one element in the buffer, otherwise
    /// undefined behavior is imminent.
    unsafe fn pop_unchecked(&mut self) -> T {
        let mut res: MaybeUninit<T> = MaybeUninit::uninit();
        // SAFETY:
        // - inner fields are not pub
        // - memory is initialized (see: check above)
        let last = self.capacity() - 1;
        unsafe {
            core::mem::swap(self.inner_mut().get_unchecked_mut(last), &mut res);
        }

        *self.capacity_mut() -= 1;

        // SAFETY:
        // - res is initialized because the value contained in the stack
        // originally is now inhabitting the previously uninitialized memory from swap
        unsafe { res.assume_init() }
    }
    //

    /// If the each element of the array is initialized, then it be casted into a non-lazy one.
    // fn as_array_init(self) -> Option<[T; SIZE]> {
    //     <[T; SIZE]>::try_from(self).ok()
    // }

    /// Swaps the element at index with the last element in the array and removes it from the
    /// array. If the index is the final element in the array, it is removed and the order of
    /// is elements preserved.
    fn swap_remove(&mut self, index: usize) -> Option<T> {
        if &index >= self.capacity() {
            return None;
        }

        unsafe {
            let ptr = self.inner_mut().as_mut_ptr();
            let last = self.capacity() - 1;
            core::ptr::swap(ptr.add(index), ptr.add(last));
            Some(self.pop_unchecked())
        }
    }
}

macro_rules! array_impl {
    ($($t:ty | $name:ident),+) => {
        $(
            impl<T, const SIZE: usize> FxArray<T, SIZE> for $t {
                fn new() -> Self {
                    let inner = [const { MaybeUninit::uninit() }; SIZE];
                    let capacity = 0;
                    Self { inner, capacity }
                }

                fn capacity(&self) -> &usize {
                    &self.capacity
                }

                fn capacity_mut(&mut self) -> &mut usize {
                    &mut self.capacity
                }

                fn inner_mut(&mut self) -> &mut [MaybeUninit<T>] {
                    &mut self.inner
                }

                fn get_inner(&self) -> &[MaybeUninit<T>] {
                    &self.inner
                }

            }

            impl<T, const SIZE: usize> Index<usize> for $t {
                type Output = T;

                fn index(&self, index: usize) -> &Self::Output {
                    assert!(index < self.len());
                    unsafe { self.inner.get_unchecked(index).assume_init_ref() }
                }
            }

            impl<T, const SIZE: usize> IndexMut<usize> for $t {
                fn index_mut(&mut self, index: usize) -> &mut Self::Output {
                    assert!(index < self.len());
                    unsafe { self.inner.get_unchecked_mut(index).assume_init_mut() }
                }
            }

            impl<T, const SIZE: usize> Deref for $t {
                type Target = [T];

                fn deref(&self) -> &Self::Target {
                    self.get_slice()
                }
            }

            impl<T, const SIZE: usize> DerefMut for $t {
                fn deref_mut(&mut self) -> &mut Self::Target {
                    self.get_mut_slice()
                }
            }

            impl<T, const SIZE: usize> TryFrom<$t> for [T; SIZE] {
                type Error = Error;

                fn try_from(value: $t) -> Result<Self, Self::Error> {
                    if value.capacity < SIZE {
                        return Err(Error::NotInitialized);
                    }

                    unsafe { Ok(value.inner.as_ptr().cast::<[T; SIZE]>().read()) }
                }
            }
            impl<T: Hash, const SIZE: usize> Hash for $t {
                fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
                    self.get_slice().hash(state);
                }
            }

            impl<T: PartialEq, const SIZE: usize> PartialEq for $t {
                fn eq(&self, other: &Self) -> bool {
                    self.get_slice() == other.get_slice() && self.capacity == other.capacity
                }
            }

            impl<T: PartialEq + Eq, const SIZE: usize> Eq for $t {}

            #[cfg(feature = "serde")]
            pub mod $name{
                #[allow(unused)]
                use super::{Array, FxArray, HArray};
                use core::{fmt, marker::PhantomData};
                use serde::{
                    de::{Deserialize, Deserializer, SeqAccess, Visitor},
                    ser::Serialize,
                };

                impl<const SIZE: usize, T: Clone + Serialize> Serialize for $t {
                    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
                    where
                        S: serde::Serializer,
                    {
                        self.get_slice().serialize(serializer)
                    }
                }

                impl<'de, T, const SIZE: usize> Deserialize<'de> for $t
                where
                    T: Deserialize<'de>,
                {
                    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
                    where
                        D: Deserializer<'de>,
                    {
                        deserializer.deserialize_seq(ArrayVisitor(PhantomData))
                    }
                }

                struct ArrayVisitor<T, const SIZE: usize>(PhantomData<T>);

                impl<'de, T, const SIZE: usize> Visitor<'de> for ArrayVisitor<T, SIZE>
                where
                    T: Deserialize<'de>,
                {
                    type Value = $t;

                    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                        write!(formatter, "a sequence with at most {} elements", SIZE)
                    }

                    fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
                    where
                        A: SeqAccess<'de>,
                    {
                        let mut array = <$t as FxArray<T, SIZE>>::new();
                        while let Some(elem) = seq.next_element()? {
                            array
                                .push(elem)
                                .map_err(|_| serde::de::Error::custom("Buffer is too small"))?;
                        }
                        Ok(array)
                    }
                }
            }
        )+
    };
}

impl<T, const SIZE: usize> From<Array<T, SIZE>> for HArray<T, SIZE> {
    fn from(value: Array<T, SIZE>) -> Self {
        HArray {
            inner: value.inner,
            capacity: value.capacity,
        }
    }
} 

array_impl!(HArray<T, SIZE> | h_array_serde, Array<T, SIZE> | array_serde);

#[derive(Debug)]
pub enum Error {
    Overflow,
    Underflow,
    NotInitialized,
}

impl Display for Error {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::Overflow => write!(f, "Error: Overflow"),
            Error::Underflow => write!(f, "Error: Underflow"),
            Error::NotInitialized => {
                write!(f, "Error: All members of the array must be initialized.")
            }
        }
    }
}

impl core::error::Error for Error {}

#[cfg(test)]
pub mod test {
    use super::*;
    extern crate alloc;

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

    #[test]
    pub fn extend_from_slice() -> Result<(), super::Error> {
        let mut stack: Array<u32, 20> = Array::new();
        let mut stack2: Array<u32, 10> = Array::new();

        for i in 0..10 {
            stack.push(i)?;
            stack2.push(i)?;
        }
        stack.copy_from_slice(&stack2);

        assert!(stack.get_slice() == &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);

        Ok(())
    }

    #[should_panic]
    #[test]
    pub fn extend_from_slice_panic_on_oob() {
        let mut stack: Array<u32, 20> = Array::new();
        let mut stack2: Array<u32, 11> = Array::new();
        for i in 0..10 {
            stack.push(i).unwrap();
            stack2.push(i).unwrap();
        }
        stack2.push(0).unwrap();
        stack.copy_from_slice(&stack2);
    }

    #[test]
    pub fn clone_from_slice() {
        use alloc::string::String;
        let src = &[String::new(), String::new()];
        let mut array: HArray<String, 2> = HArray::new();
        array.clone_from_slice(src);
        assert_eq!(array.get_slice(), src);
    }

    #[test]
    pub fn try_from() {
        let mut stack: Array<u32, 10> = Array::new();
        for i in 0..10 {
            stack.push(i).unwrap();
        }
        assert!(<[u32; 10]>::try_from(stack).is_ok());
    }

    #[test]
    pub fn try_from_not_fully_init_err() {
        let mut stack: Array<u32, 10> = Array::new();
        for i in 0..9 {
            stack.push(i).unwrap();
        }
        assert!(<[u32; 10]>::try_from(stack).is_err());
    }

    #[test]
    pub fn get_slice() {
        let stack: Array<u32, 0> = Array::new();
        let s = stack.get_slice();
        assert!(s.is_empty());
    }

    #[should_panic]
    #[test]
    pub fn index_oob() {
        let stack: Array<u32, 10> = Array::new();
        stack[1];
    }

    #[test]
    pub fn index() {
        let mut stack: Array<u32, 10> = Array::new();
        stack.push(0).unwrap();
        assert_eq!(stack[0], 0u32);
    }

    #[test]
    pub fn swap_remove_0() {
        let mut stack: Array<u32> = Array::new();
        stack.push(0).unwrap();
        stack.push(1).unwrap();
        stack.push(2).unwrap();
        stack.swap_remove(0).unwrap();
        assert_eq!(stack.get_slice(), &[2, 1]);
    }

    #[test]
    pub fn swap_remove_1() {
        let mut stack: Array<u32> = Array::new();
        stack.push(0).unwrap();
        stack.push(1).unwrap();
        stack.push(2).unwrap();
        stack.swap_remove(2).unwrap();
        assert_eq!(stack.get_slice(), &[0, 1]);
    }

    #[test]
    pub fn swap_remove_oob() {
        let mut stack: Array<u32> = Array::new();
        stack.push(0).unwrap();
        assert!(stack.swap_remove(1).is_none());
    }

    #[test]
    pub fn swap_remove_empty_array() {
        let mut stack: Array<u32> = Array::new();
        assert!(stack.swap_remove(0).is_none());
    }

    #[test]
    #[cfg(feature = "serde")]
    pub fn serde() {
        let mut arr: Array<i32> = Array::new();
        arr.push(0).unwrap();
        arr.push(1).unwrap();
        arr.push(2).unwrap();

        let mut vec = alloc::vec::Vec::new();
        vec.push(0);
        vec.push(1);
        vec.push(2);

        let ser_arr = serde_json::to_string(&arr).unwrap();
        let ser_vec = serde_json::to_string(&vec).unwrap();

        assert_eq!(ser_arr, ser_vec);

        let deser_arr: Array<i32> = serde_json::from_str(&ser_arr).unwrap();
        assert_eq!(deser_arr, arr);
    }
}
