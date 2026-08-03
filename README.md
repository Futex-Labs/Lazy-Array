# LazyArray: a stack based buffer that permits lazy initialization.

Initializing a large stack allocation can be costly or just inconvenient.
LazyArray delays the need to initialize the entire stack allocation.
LazyArray is particularly useful if want to similar ergonomics to alloc::vec::Vec without
allocating memory on the heap. LazyArray has no dependencies, not even the standard library.

  ```rust
  use lazy_array::{Array, array};

  // The default size is 32, the capcity can be changed
  // by adding or changing the const generic. For example,
  // changing the capacity to 300 would look as follows:
  let mut array: Array<i32, 300> = Array::new();

  // You can push to the array if it has enough room.
  array.push(2).unwrap();
  array.push(3).unwrap();
  let popped = array.pop();

  assert!(popped.is_ok_and(|e| e.eq(&3)));
  assert_eq!(array.len(), 1);

  array[0] = 1;
  assert!(array.get(0).is_some_and(|e| e.eq(&1)));

  // This library also offers a shorthand for (partially) initialized arrays.
  // Usage of this macro will force the developer to declare the size 
  // of the array as it cannot be inferred from usage.
  let example: Array<_, 10> = array![1, 2, 3];

  ```

# Feature Flags

This crate optionally supports serde for serialization and deserialization.

```toml
lazy_array = { version = "0.1.0", features = ["serde"] }
```
