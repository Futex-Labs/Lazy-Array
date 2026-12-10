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

mod private {
    pub trait Sealed {}
}

#[derive(Debug)]
pub struct HArray<T, const SIZE: usize = 32> {
    pub(crate) inner: [MaybeUninit<T>; SIZE],
    pub(crate) capacity: usize,
}

impl<T: Clone, const SIZE: usize> Clone for HArray<T, SIZE> {
    fn clone(&self) -> Self {
        let mut new: HArray<T, SIZE> = HArray::new();
        new.clone_from_slice(self.get_slice());
        new
    }
}

impl<T: Clone, const SIZE: usize> FxArrayClone<T, SIZE> for HArray<T, SIZE> {}
impl<T, const SIZE: usize> Drop for HArray<T, SIZE> {
    fn drop(&mut self) {
        if core::mem::needs_drop::<T>() {
            // SAFETY: Elements `0..self.capacity` are initialized and valid to drop,
            // and `self` is being dropped so they will not be accessed again.
            unsafe {
                ptr::drop_in_place(ptr::slice_from_raw_parts_mut(
                    self.inner.as_mut_ptr().cast::<T>(),
                    self.capacity,
                ));
            }
        }
    }
}

/// A stack-allocated, lazily initialized fixed-capacity array for `Copy` types.
///
/// Requiring `T: Copy` guarantees at compile time that elements cannot implement `Drop`,
/// preventing accidental memory leaks while allowing `Array` itself to implement `Copy`.
/// For non-`Copy` or heap-allocated types (such as `String` or `Vec`), use [`HArray`].
///
/// ```compile_fail
/// use fx_array::{Array, FxArray};
///
/// let _arr: Array<String, 4> = Array::new();
/// ```
#[derive(Debug)]
pub struct Array<T: Copy, const SIZE: usize = 32> {
    pub(crate) inner: [MaybeUninit<T>; SIZE],
    pub(crate) capacity: usize,
}

impl<T: Copy, const SIZE: usize> Clone for Array<T, SIZE> {
    fn clone(&self) -> Self { *self }
}

impl<T: Copy, const SIZE: usize> Default for Array<T, SIZE> {
    fn default() -> Self {
        Array::<T, SIZE>::new()
    }
}

impl<T: Copy, const SIZE: usize> Copy for Array<T, SIZE> {}
impl<T: Copy, const SIZE: usize> FxArrayCopy<T, SIZE> for Array<T, SIZE> {
    fn copy_from_slice(&mut self, src: &[T]) {
        assert!(self.room_left() >= src.len());
        let dst = self.inner[self.capacity..].as_mut_ptr().cast::<T>();
        // SAFETY:
        // - `src.len() <= self.room_left() == SIZE - self.capacity`, so `dst` has room for `src.len()` elements.
        // - `src` and `self.inner` cannot overlap because `&mut self` is an exclusive borrow.
        // - `MaybeUninit<T>` has the same layout and alignment as `T`.
        // - `T: Copy`, so bitwise copying is valid.
        unsafe {
            ptr::copy_nonoverlapping(src.as_ptr(), dst, src.len());
        }
        self.capacity += src.len();
    }
}

trait FxArrayClone<T: Clone, const SIZE: usize>: FxArray<T, SIZE> {
    /// Extends the buffer from a slice, but panics if there is not enough room.
    fn clone_from_slice(&mut self, src: &[T]) {
        assert!(self.room_left() >= src.len());
        for i in src.iter() {
            unsafe {
                self.push_unchecked(i.clone());
            }
        }
    }
}

pub trait FxArrayCopy<T: Copy, const SIZE: usize>: FxArray<T, SIZE> {
    /// Extends the buffer from a slice, but panics if there is not enough room.
    fn copy_from_slice(&mut self, src: &[T]);
}

pub trait FxArray<T, const SIZE: usize>: private::Sealed {
    fn new() -> Self;

    /// This is the overall size that the array can store.
    fn size(&self) -> usize {
        SIZE
    }

    /// This is true when the buffer is fully uninitialized.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The total number of elements currently stored.
    fn len(&self) -> usize;

    /// This is true when the buffer is at capacity.
    #[inline(always)]
    fn is_max_size(&self) -> bool {
        self.len() == SIZE
    }

    /// Returns the amount of room left in the buffer.
    #[inline]
    fn room_left(&self) -> usize {
        SIZE - self.len()
    }

    /// Returns a reference an element in the buffer;
    /// None if `index` is out of bounds.
    fn get(&self, index: usize) -> Option<&T>;

    /// Returns a mutable reference an element in the buffer;
    /// None if `index` is out of bounds.
    fn get_mut(&mut self, index: usize) -> Option<&mut T>;

    /// Gets an initialized slice of memory from the buffer.
    fn get_slice(&self) -> &[T];

    /// Gets an initialized slice of memory from the buffer.
    fn get_mut_slice(&mut self) -> &mut [T];

    /// Appends T to the buffer.
    ///
    /// # Safety
    ///
    /// The developer must guarantee that the buffer will not overflow its bounds
    /// (`self.len() < SIZE`). Failure to uphold this invariant will result in
    /// undefined behavior.
    unsafe fn push_unchecked(&mut self, value: T);

    /// Appends T to the buffer. Returns Error::Overflow if there is not enough room.
    fn push(&mut self, value: T) -> Result<(), Error> {
        if self.len() >= SIZE {
            Err(Error::Overflow)?;
        }

        // SAFETY: Checked `self.len() < SIZE` above.
        unsafe { self.push_unchecked(value) }
        Ok(())
    }

    /// Removes the last element in the buffer and returns it.
    /// Returns Error::Underflow if there are no elements left.
    fn pop(&mut self) -> Result<T, Error> {
        if self.is_empty() {
            Err(Error::Underflow)?
        }

        // SAFETY: Checked `!self.is_empty()` above.
        Ok(unsafe { self.pop_unchecked() })
    }

    /// Removes the last element in the buffer and returns it.
    ///
    /// # Safety
    ///
    /// There must be at least one element in the buffer (`!self.is_empty()`),
    /// otherwise undefined behavior is imminent.
    unsafe fn pop_unchecked(&mut self) -> T;

    /// Swaps the element at index with the last element in the array and removes it from the
    /// array. If the index is the final element in the array, it is removed and the order of
    /// is elements preserved.
    fn swap_remove(&mut self, index: usize) -> Option<T>;
}

macro_rules! array_impl {
    ($($t:ty $([$($bound:path),+])? | $name:ident),+) => {
        $(
            impl<T, const SIZE: usize> private::Sealed for $t
            where
                $($(T: $bound,)+)?
            {}

            impl<T, const SIZE: usize> FxArray<T, SIZE> for $t
            where
                $($(T: $bound,)+)?
            {
                fn new() -> Self {
                    let inner = [const { MaybeUninit::uninit() }; SIZE];
                    let capacity = 0;
                    Self { inner, capacity }
                }

                fn len(&self) -> usize {
                    self.capacity
                }

                fn get(&self, index: usize) -> Option<&T> {
                    if index >= self.capacity {
                        return None;
                    }

                    // SAFETY: `index < self.capacity <= SIZE` and elements `0..self.capacity` are initialized.
                    Some(unsafe { self.inner.get_unchecked(index).assume_init_ref() })
                }

                fn get_mut(&mut self, index: usize) -> Option<&mut T> {
                    if index >= self.capacity {
                        return None;
                    }

                    // SAFETY: `index < self.capacity <= SIZE` and elements `0..self.capacity` are initialized.
                    Some(unsafe { self.inner.get_unchecked_mut(index).assume_init_mut() })
                }

                fn get_slice(&self) -> &[T] {
                    // SAFETY: `self.capacity <= SIZE` and elements `0..self.capacity` are initialized.
                    let slice = unsafe { self.inner.get_unchecked(0..self.capacity) };
                    unsafe { slice.assume_init_ref() }
                }

                fn get_mut_slice(&mut self) -> &mut [T] {
                    // SAFETY: `self.capacity <= SIZE` and elements `0..self.capacity` are initialized.
                    unsafe {
                        let slice = self.inner.get_unchecked_mut(0..self.capacity);
                        slice.assume_init_mut()
                    }
                }

                unsafe fn push_unchecked(&mut self, value: T) {
                    // SAFETY: Caller guarantees `self.capacity < SIZE`.
                    unsafe {
                        *self.inner.get_unchecked_mut(self.capacity) = MaybeUninit::new(value);
                    }
                    self.capacity += 1;
                }

                unsafe fn pop_unchecked(&mut self) -> T {
                    let last = self.capacity - 1;
                    self.capacity = last;
                    // SAFETY: Caller guarantees `self.capacity >= 1` prior to call, so `last < SIZE`
                    // and `self.inner[last]` is initialized. `self.capacity` has been decremented so
                    // this slot will not be read or dropped again.
                    unsafe { self.inner.get_unchecked(last).assume_init_read() }
                }

                fn swap_remove(&mut self, index: usize) -> Option<T> {
                    if index >= self.capacity {
                        return None;
                    }

                    let last = self.capacity - 1;
                    if index != last {
                        self.inner.swap(index, last);
                    }

                    // SAFETY: `index < self.capacity`, so `self.capacity >= 1`.
                    Some(unsafe { self.pop_unchecked() })
                }
            }

            impl<T, const SIZE: usize> Index<usize> for $t
            where
                $($(T: $bound,)+)?
            {
                type Output = T;

                fn index(&self, index: usize) -> &Self::Output {
                    assert!(index < self.len());
                    unsafe { self.inner.get_unchecked(index).assume_init_ref() }
                }
            }

            impl<T, const SIZE: usize> IndexMut<usize> for $t
            where
                $($(T: $bound,)+)?
            {
                fn index_mut(&mut self, index: usize) -> &mut Self::Output {
                    assert!(index < self.len());
                    unsafe { self.inner.get_unchecked_mut(index).assume_init_mut() }
                }
            }

            impl<T, const SIZE: usize> Deref for $t
            where
                $($(T: $bound,)+)?
            {
                type Target = [T];

                fn deref(&self) -> &Self::Target {
                    self.get_slice()
                }
            }

            impl<T, const SIZE: usize> DerefMut for $t
            where
                $($(T: $bound,)+)?
            {
                fn deref_mut(&mut self) -> &mut Self::Target {
                    self.get_mut_slice()
                }
            }

            impl<T, const SIZE: usize> TryFrom<$t> for [T; SIZE]
            where
                $($(T: $bound,)+)?
            {
                type Error = Error;

                fn try_from(value: $t) -> Result<Self, Self::Error> {
                    if value.capacity < SIZE {
                        return Err(Error::NotInitialized);
                    }

                    let value = core::mem::ManuallyDrop::new(value);
                    // SAFETY:
                    // - `value.capacity == SIZE`, so all `SIZE` elements of `value.inner` are initialized.
                    // - `[MaybeUninit<T>; SIZE]` has the same size, alignment, and layout as `[T; SIZE]`.
                    // - Wrapping `value` in `ManuallyDrop` prevents `Drop` (e.g. `HArray::drop`) from
                    //   running and double-freeing the moved-out elements.
                    unsafe { Ok((&raw const value.inner).cast::<[T; SIZE]>().read()) }
                }
            }
            impl<T: Hash, const SIZE: usize> Hash for $t
            where
                $($(T: $bound,)+)?
            {
                fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
                    self.get_slice().hash(state);
                }
            }

            impl<T: PartialEq, const SIZE: usize> PartialEq for $t
            where
                $($(T: $bound,)+)?
            {
                fn eq(&self, other: &Self) -> bool {
                    self.get_slice() == other.get_slice() && self.capacity == other.capacity
                }
            }

            impl<T: PartialEq + Eq, const SIZE: usize> Eq for $t
            where
                $($(T: $bound,)+)?
            {}

            #[cfg(feature = "serde")]
            pub mod $name{
                #[allow(unused)]
                use super::{Array, FxArray, HArray};
                use core::{fmt, marker::PhantomData};
                use serde::{
                    de::{Deserialize, Deserializer, SeqAccess, Visitor},
                    ser::Serialize,
                };

                impl<const SIZE: usize, T: Clone + Serialize> Serialize for $t
                where
                    $($(T: $bound,)+)?
                {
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
                    $($(T: $bound,)+)?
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
                    $($(T: $bound,)+)?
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

impl<T: Copy, const SIZE: usize> From<Array<T, SIZE>> for HArray<T, SIZE> {
    fn from(value: Array<T, SIZE>) -> Self {
        HArray {
            inner: value.inner,
            capacity: value.capacity,
        }
    }
}

array_impl!(HArray<T, SIZE> | h_array_serde, Array<T, SIZE> [Copy] | array_serde);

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
                .first()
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
                .first()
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

        assert!(stack.get_slice() == [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);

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
        let _ = stack[1];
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

    mod soundness_tests {
        extern crate std;

        use super::*;
        use alloc::{rc::Rc, string::String};
        use core::cell::Cell;

        struct DropCounter {
            id: usize,
            drops: Rc<Cell<usize>>,
        }

        impl DropCounter {
            fn new(id: usize, drops: &Rc<Cell<usize>>) -> Self {
                Self {
                    id,
                    drops: Rc::clone(drops),
                }
            }
        }

        impl Drop for DropCounter {
            fn drop(&mut self) {
                self.drops.set(self.drops.get() + 1);
            }
        }

        #[test]
        fn try_from_harray_no_double_free_strings() {
            let mut arr: HArray<String, 3> = HArray::new();
            arr.push(String::from("alpha")).unwrap();
            arr.push(String::from("beta")).unwrap();
            arr.push(String::from("gamma")).unwrap();

            let raw: [String; 3] = <[String; 3]>::try_from(arr).unwrap();
            assert_eq!(raw, ["alpha", "beta", "gamma"]);
        }

        #[test]
        fn try_from_harray_drop_count_ok_and_err() {
            let drops = Rc::new(Cell::new(0));
            {
                let mut arr: HArray<DropCounter, 3> = HArray::new();
                arr.push(DropCounter::new(1, &drops)).unwrap();
                arr.push(DropCounter::new(2, &drops)).unwrap();
                arr.push(DropCounter::new(3, &drops)).unwrap();

                let raw: [DropCounter; 3] = <[DropCounter; 3]>::try_from(arr).unwrap();
                // Moving out of HArray must NOT drop the elements.
                assert_eq!(drops.get(), 0);
                assert_eq!(raw[0].id, 1);
                assert_eq!(raw[1].id, 2);
                assert_eq!(raw[2].id, 3);
            }
            // Dropping `[DropCounter; 3]` drops each element exactly once.
            assert_eq!(drops.get(), 3);

            // On Err, the partially initialized HArray must drop its elements once.
            let err_drops = Rc::new(Cell::new(0));
            let mut partial: HArray<DropCounter, 3> = HArray::new();
            partial.push(DropCounter::new(1, &err_drops)).unwrap();
            partial.push(DropCounter::new(2, &err_drops)).unwrap();
            assert!(<[DropCounter; 3]>::try_from(partial).is_err());
            assert_eq!(err_drops.get(), 2);
        }

        #[test]
        fn harray_swap_remove_drop_and_order() {
            let drops = Rc::new(Cell::new(0));
            {
                let mut arr: HArray<DropCounter, 4> = HArray::new();
                arr.push(DropCounter::new(10, &drops)).unwrap();
                arr.push(DropCounter::new(20, &drops)).unwrap();
                arr.push(DropCounter::new(30, &drops)).unwrap();

                let removed = arr.swap_remove(0).unwrap();
                assert_eq!(removed.id, 10);
                assert_eq!(drops.get(), 0);
                drop(removed);
                assert_eq!(drops.get(), 1);
                assert_eq!(arr.len(), 2);
                assert_eq!(arr[0].id, 30);
                assert_eq!(arr[1].id, 20);

                // Remove last element
                let removed_last = arr.swap_remove(1).unwrap();
                assert_eq!(removed_last.id, 20);
                drop(removed_last);
                assert_eq!(drops.get(), 2);
                assert_eq!(arr.len(), 1);
                assert_eq!(arr[0].id, 30);

                // Remove only remaining element
                let removed_only = arr.swap_remove(0).unwrap();
                assert_eq!(removed_only.id, 30);
                drop(removed_only);
                assert_eq!(drops.get(), 3);
                assert!(arr.is_empty());
                assert!(arr.swap_remove(0).is_none());
            }
            assert_eq!(drops.get(), 3);
        }

        #[test]
        fn harray_pop_drop_counts_and_from_array() {
            let drops = Rc::new(Cell::new(0));
            let mut harr: HArray<DropCounter, 4> = HArray::new();
            harr.push(DropCounter::new(1, &drops)).unwrap();
            harr.push(DropCounter::new(2, &drops)).unwrap();
            harr.push(DropCounter::new(3, &drops)).unwrap();

            let popped = harr.pop().unwrap();
            assert_eq!(popped.id, 3);
            assert_eq!(drops.get(), 0);
            drop(popped);
            assert_eq!(drops.get(), 1);

            drop(harr);
            assert_eq!(drops.get(), 3);

            let mut arr: Array<i32, 4> = Array::new();
            arr.push(10).unwrap();
            arr.push(20).unwrap();
            let converted: HArray<i32, 4> = HArray::from(arr);
            assert_eq!(converted.get_slice(), &[10, 20]);
        }

        #[test]
        fn harray_clone_panic_safety() {
            struct PanicOnClone {
                should_panic: bool,
                drops: Rc<Cell<usize>>,
            }

            impl Clone for PanicOnClone {
                fn clone(&self) -> Self {
                    if self.should_panic {
                        panic!("clone panic");
                    }
                    Self {
                        should_panic: false,
                        drops: Rc::clone(&self.drops),
                    }
                }
            }

            impl Drop for PanicOnClone {
                fn drop(&mut self) {
                    self.drops.set(self.drops.get() + 1);
                }
            }

            let drops = Rc::new(Cell::new(0));
            let mut arr: HArray<PanicOnClone, 4> = HArray::new();
            arr.push(PanicOnClone {
                should_panic: false,
                drops: Rc::clone(&drops),
            })
            .unwrap();
            arr.push(PanicOnClone {
                should_panic: false,
                drops: Rc::clone(&drops),
            })
            .unwrap();
            arr.push(PanicOnClone {
                should_panic: true,
                drops: Rc::clone(&drops),
            })
            .unwrap();

            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _cloned = arr.clone();
            }));
            assert!(result.is_err());
            // The 2 elements cloned before the panic must be dropped exactly once.
            assert_eq!(drops.get(), 2);

            drop(arr);
            // Plus the 3 original elements.
            assert_eq!(drops.get(), 5);
        }

        #[test]
        fn harray_drop_panic_drops_remaining() {
            struct PanicOnDrop {
                should_panic: bool,
                drops: Rc<Cell<usize>>,
            }

            impl Drop for PanicOnDrop {
                fn drop(&mut self) {
                    self.drops.set(self.drops.get() + 1);
                    if self.should_panic {
                        panic!("drop panic");
                    }
                }
            }

            let drops = Rc::new(Cell::new(0));
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut arr: HArray<PanicOnDrop, 3> = HArray::new();
                arr.push(PanicOnDrop {
                    should_panic: true,
                    drops: Rc::clone(&drops),
                })
                .unwrap();
                arr.push(PanicOnDrop {
                    should_panic: false,
                    drops: Rc::clone(&drops),
                })
                .unwrap();
                arr.push(PanicOnDrop {
                    should_panic: false,
                    drops: Rc::clone(&drops),
                })
                .unwrap();
            }));
            assert!(result.is_err());
            // All 3 elements must have been dropped despite element 0 panicking.
            assert_eq!(drops.get(), 3);
        }

        #[test]
        fn zero_sized_type_with_drop() {
            use core::sync::atomic::{AtomicUsize, Ordering};
            static ZST_DROPS: AtomicUsize = AtomicUsize::new(0);

            struct ZstDrop;
            impl Drop for ZstDrop {
                fn drop(&mut self) {
                    ZST_DROPS.fetch_add(1, Ordering::SeqCst);
                }
            }

            ZST_DROPS.store(0, Ordering::SeqCst);
            {
                let mut arr: HArray<ZstDrop, 3> = HArray::new();
                arr.push(ZstDrop).unwrap();
                arr.push(ZstDrop).unwrap();
                arr.push(ZstDrop).unwrap();
                let popped = arr.swap_remove(0).unwrap();
                drop(popped);
                assert_eq!(ZST_DROPS.load(Ordering::SeqCst), 1);
                arr.push(ZstDrop).unwrap();
                let raw: [ZstDrop; 3] = <[ZstDrop; 3]>::try_from(arr).unwrap();
                assert_eq!(ZST_DROPS.load(Ordering::SeqCst), 1);
                drop(raw);
            }
            assert_eq!(ZST_DROPS.load(Ordering::SeqCst), 4);
        }

        #[test]
        fn zero_capacity_arrays() {
            let mut arr: Array<u32, 0> = Array::new();
            assert!(arr.is_empty());
            assert!(arr.is_max_size());
            assert_eq!(arr.room_left(), 0);
            assert!(arr.push(1).is_err());
            assert!(arr.pop().is_err());
            assert!(arr.get(0).is_none());
            assert!(arr.get_mut(0).is_none());
            assert!(arr.swap_remove(0).is_none());
            arr.copy_from_slice(&[]);
            assert!(arr.get_slice().is_empty());
            assert!(arr.get_mut_slice().is_empty());
            let empty: [u32; 0] = <[u32; 0]>::try_from(arr).unwrap();
            assert!(empty.is_empty());

            let mut harr: HArray<String, 0> = HArray::new();
            assert!(harr.push(String::new()).is_err());
            assert!(harr.pop().is_err());
            assert!(harr.swap_remove(0).is_none());
            let empty_h: [String; 0] = <[String; 0]>::try_from(harr).unwrap();
            assert!(empty_h.is_empty());
        }
    }
}
