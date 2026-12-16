//! A UTF-8鈥揺ncoded, growable string.
//!
//! This module contains the [`String`] type, the [`ToString`] trait for
//! converting to strings, and several error types that may result from
//! working with [`String`]s.
//!
//! # Examples
//!
//! There are multiple ways to create a new [`String`] from a string literal:
//!
//! ```
//! let s = "Hello".to_string();
//!
//! let s = String::from("world");
//! let s: String = "also this".into();
//! ```
//!
//! You can create a new [`String`] from an existing one by concatenating with
//! `+`:
//!
//! ```
//! let s = "Hello".to_string();
//!
//! let message = s + " world!";
//! ```
//!
//! If you have a vector of valid UTF-8 bytes, you can make a [`String`] out of
//! it. You can do the reverse too.
//!
//! ```
//! let sparkle_heart = vec![240, 159, 146, 150];
//!
//! // We know these bytes are valid, so we'll use `unwrap()`.
//! let sparkle_heart = String::from_utf8(sparkle_heart).unwrap();
//!
//! assert_eq!("馃挅", sparkle_heart);
//!
//! let bytes = sparkle_heart.into_bytes();
//!
//! assert_eq!(bytes, [240, 159, 146, 150]);
//! ```

#![stable(feature = "rust1", since = "1.0.0")]

use core::error::Error;
use core::iter::FusedIterator;
#[cfg(not(no_global_oom_handling))]
use core::iter::from_fn;
#[cfg(not(no_global_oom_handling))]
use core::num::Saturating;
#[cfg(not(no_global_oom_handling))]
use core::ops::Add;
#[cfg(not(no_global_oom_handling))]
use core::ops::AddAssign;
use core::ops::{self, Range, RangeBounds};
use core::str::pattern::{Pattern, Utf8Pattern};
use core::{fmt, hash, hint, ptr, slice};

#[cfg(not(no_global_oom_handling))]
use crate::alloc::Allocator;
#[cfg(not(no_global_oom_handling))]
use crate::borrow::{Cow, ToOwned};
use crate::boxed::Box;
use crate::collections::TryReserveError;
use crate::str::{self, CharIndices, Chars, Utf8Error, from_utf8_unchecked_mut};
#[cfg(not(no_global_oom_handling))]
use crate::str::{FromStr, from_boxed_utf8_unchecked};
use crate::vec::{self, Vec};

/// A UTF-8鈥揺ncoded, growable string.
///
/// `String` is the most common string type. It has ownership over the contents
/// of the string, stored in a heap-allocated buffer (see [Representation](#representation)).
/// It is closely related to its borrowed counterpart, the primitive [`str`].
///
/// # Examples
///
/// You can create a `String` from [a literal string][`&str`] with [`String::from`]:
///
/// [`String::from`]: From::from
///
/// ```
/// let hello = String::from("Hello, world!");
/// ```
///
/// You can append a [`char`] to a `String` with the [`push`] method, and
/// append a [`&str`] with the [`push_str`] method:
///
/// ```
/// let mut hello = String::from("Hello, ");
///
/// hello.push('w');
/// hello.push_str("orld!");
/// ```
///
/// [`push`]: String::push
/// [`push_str`]: String::push_str
///
/// If you have a vector of UTF-8 bytes, you can create a `String` from it with
/// the [`from_utf8`] method:
///
/// ```
/// // some bytes, in a vector
/// let sparkle_heart = vec![240, 159, 146, 150];
///
/// // We know these bytes are valid, so we'll use `unwrap()`.
/// let sparkle_heart = String::from_utf8(sparkle_heart).unwrap();
///
/// assert_eq!("馃挅", sparkle_heart);
/// ```
///
/// [`from_utf8`]: String::from_utf8
///
/// # UTF-8
///
/// `String`s are always valid UTF-8. If you need a non-UTF-8 string, consider
/// [`OsString`]. It is similar, but without the UTF-8 constraint. Because UTF-8
/// is a variable width encoding, `String`s are typically smaller than an array of
/// the same `char`s:
///
/// ```
/// // `s` is ASCII which represents each `char` as one byte
/// let s = "hello";
/// assert_eq!(s.len(), 5);
///
/// // A `char` array with the same contents would be longer because
/// // every `char` is four bytes
/// let s = ['h', 'e', 'l', 'l', 'o'];
/// let size: usize = s.into_iter().map(|c| size_of_val(&c)).sum();
/// assert_eq!(size, 20);
///
/// // However, for non-ASCII strings, the difference will be smaller
/// // and sometimes they are the same
/// let s = "馃挅馃挅馃挅馃挅馃挅";
/// assert_eq!(s.len(), 20);
///
/// let s = ['馃挅', '馃挅', '馃挅', '馃挅', '馃挅'];
/// let size: usize = s.into_iter().map(|c| size_of_val(&c)).sum();
/// assert_eq!(size, 20);
/// ```
///
/// This raises interesting questions as to how `s[i]` should work.
/// What should `i` be here? Several options include byte indices and
/// `char` indices but, because of UTF-8 encoding, only byte indices
/// would provide constant time indexing. Getting the `i`th `char`, for
/// example, is available using [`chars`]:
///
/// ```
/// let s = "hello";
/// let third_character = s.chars().nth(2);
/// assert_eq!(third_character, Some('l'));
///
/// let s = "馃挅馃挅馃挅馃挅馃挅";
/// let third_character = s.chars().nth(2);
/// assert_eq!(third_character, Some('馃挅'));
/// ```
///
/// Next, what should `s[i]` return? Because indexing returns a reference
/// to underlying data it could be `&u8`, `&[u8]`, or something similar.
/// Since we're only providing one index, `&u8` makes the most sense but that
/// might not be what the user expects and can be explicitly achieved with
/// [`as_bytes()`]:
///
/// ```
/// // The first byte is 104 - the byte value of `'h'`
/// let s = "hello";
/// assert_eq!(s.as_bytes()[0], 104);
/// // or
/// assert_eq!(s.as_bytes()[0], b'h');
///
/// // The first byte is 240 which isn't obviously useful
/// let s = "馃挅馃挅馃挅馃挅馃挅";
/// assert_eq!(s.as_bytes()[0], 240);
/// ```
///
/// Due to these ambiguities/restrictions, indexing with a `usize` is simply
/// forbidden:
///
/// ```compile_fail,E0277
/// let s = "hello";
///
/// // The following will not compile!
/// println!("The first letter of s is {}", s[0]);
/// ```
///
/// It is more clear, however, how `&s[i..j]` should work (that is,
/// indexing with a range). It should accept byte indices (to be constant-time)
/// and return a `&str` which is UTF-8 encoded. This is also called "string slicing".
/// Note this will panic if the byte indices provided are not character
/// boundaries - see [`is_char_boundary`] for more details. See the implementations
/// for [`SliceIndex<str>`] for more details on string slicing. For a non-panicking
/// version of string slicing, see [`get`].
///
/// [`OsString`]: ../../std/ffi/struct.OsString.html "ffi::OsString"
/// [`SliceIndex<str>`]: core::slice::SliceIndex
/// [`as_bytes()`]: str::as_bytes
/// [`get`]: str::get
/// [`is_char_boundary`]: str::is_char_boundary
///
/// The [`bytes`] and [`chars`] methods return iterators over the bytes and
/// codepoints of the string, respectively. To iterate over codepoints along
/// with byte indices, use [`char_indices`].
///
/// [`bytes`]: str::bytes
/// [`chars`]: str::chars
/// [`char_indices`]: str::char_indices
///
/// # Deref
///
/// `String` implements <code>[Deref]<Target = [str]></code>, and so inherits all of [`str`]'s
/// methods. In addition, this means that you can pass a `String` to a
/// function which takes a [`&str`] by using an ampersand (`&`):
///
/// ```
/// fn takes_str(s: &str) { }
///
/// let s = String::from("Hello");
///
/// takes_str(&s);
/// ```
///
/// This will create a [`&str`] from the `String` and pass it in. This
/// conversion is very inexpensive, and so generally, functions will accept
/// [`&str`]s as arguments unless they need a `String` for some specific
/// reason.
///
/// In certain cases Rust doesn't have enough information to make this
/// conversion, known as [`Deref`] coercion. In the following example a string
/// slice [`&'a str`][`&str`] implements the trait `TraitExample`, and the function
/// `example_func` takes anything that implements the trait. In this case Rust
/// would need to make two implicit conversions, which Rust doesn't have the
/// means to do. For that reason, the following example will not compile.
///
/// ```compile_fail,E0277
/// trait TraitExample {}
///
/// impl<'a> TraitExample for &'a str {}
///
/// fn example_func<A: TraitExample>(example_arg: A) {}
///
/// let example_string = String::from("example_string");
/// example_func(&example_string);
/// ```
///
/// There are two options that would work instead. The first would be to
/// change the line `example_func(&example_string);` to
/// `example_func(example_string.as_str());`, using the method [`as_str()`]
/// to explicitly extract the string slice containing the string. The second
/// way changes `example_func(&example_string);` to
/// `example_func(&*example_string);`. In this case we are dereferencing a
/// `String` to a [`str`], then referencing the [`str`] back to
/// [`&str`]. The second way is more idiomatic, however both work to do the
/// conversion explicitly rather than relying on the implicit conversion.
///
/// # Representation
///
/// A `String` is made up of three components: a pointer to some bytes, a
/// length, and a capacity. The pointer points to the internal buffer which `String`
/// uses to store its data. The length is the number of bytes currently stored
/// in the buffer, and the capacity is the size of the buffer in bytes. As such,
/// the length will always be less than or equal to the capacity.
///
/// This buffer is always stored on the heap.
///
/// You can look at these with the [`as_ptr`], [`len`], and [`capacity`]
/// methods:
///
/// ```
/// let story = String::from("Once upon a time...");
///
/// // Deconstruct the String into parts.
/// let (ptr, len, capacity) = story.into_raw_parts();
///
/// // story has nineteen bytes
/// assert_eq!(19, len);
///
/// // We can re-build a String out of ptr, len, and capacity. This is all
/// // unsafe because we are responsible for making sure the components are
/// // valid:
/// let s = unsafe { String::from_raw_parts(ptr, len, capacity) } ;
///
/// assert_eq!(String::from("Once upon a time..."), s);
/// ```
///
/// [`as_ptr`]: str::as_ptr
/// [`len`]: String::len
/// [`capacity`]: String::capacity
///
/// If a `String` has enough capacity, adding elements to it will not
/// re-allocate. For example, consider this program:
///
/// ```
/// let mut s = String::new();
///
/// println!("{}", s.capacity());
///
/// for _ in 0..5 {
///     s.push_str("hello");
///     println!("{}", s.capacity());
/// }
/// ```
///
/// This will output the following:
///
/// ```text
/// 0
/// 8
/// 16
/// 16
/// 32
/// 32
/// ```
///
/// At first, we have no memory allocated at all, but as we append to the
/// string, it increases its capacity appropriately. If we instead use the
/// [`with_capacity`] method to allocate the correct capacity initially:
///
/// ```
/// let mut s = String::with_capacity(25);
///
/// println!("{}", s.capacity());
///
/// for _ in 0..5 {
///     s.push_str("hello");
///     println!("{}", s.capacity());
/// }
/// ```
///
/// [`with_capacity`]: String::with_capacity
///
/// We end up with a different output:
///
/// ```text
/// 25
/// 25
/// 25
/// 25
/// 25
/// 25
/// ```
///
/// Here, there's no need to allocate more memory inside the loop.
///
/// [str]: prim@str "str"
/// [`str`]: prim@str "str"
/// [`&str`]: prim@str "&str"
/// [Deref]: core::ops::Deref "ops::Deref"
/// [`Deref`]: core::ops::Deref "ops::Deref"
/// [`as_str()`]: String::as_str
#[derive(PartialEq, PartialOrd, Eq, Ord)]
#[stable(feature = "rust1", since = "1.0.0")]
#[lang = "String"]
pub struct String {
    vec: Vec<u8>,
}

/// A possible error value when converting a `String` from a UTF-8 byte vector.
///
/// This type is the error type for the [`from_utf8`] method on [`String`]. It
/// is designed in such a way to carefully avoid reallocations: the
/// [`into_bytes`] method will give back the byte vector that was used in the
/// conversion attempt.
///
/// [`from_utf8`]: String::from_utf8
/// [`into_bytes`]: FromUtf8Error::into_bytes
///
/// The [`Utf8Error`] type provided by [`std::str`] represents an error that may
/// occur when converting a slice of [`u8`]s to a [`&str`]. In this sense, it's
/// an analogue to `FromUtf8Error`, and you can get one from a `FromUtf8Error`
/// through the [`utf8_error`] method.
///
/// [`Utf8Error`]: str::Utf8Error "std::str::Utf8Error"
/// [`std::str`]: core::str "std::str"
/// [`&str`]: prim@str "&str"
/// [`utf8_error`]: FromUtf8Error::utf8_error
///
/// # Examples
///
/// ```
/// // some invalid bytes, in a vector
/// let bytes = vec![0, 159];
///
/// let value = String::from_utf8(bytes);
///
/// assert!(value.is_err());
/// assert_eq!(vec![0, 159], value.unwrap_err().into_bytes());
/// ```
#[stable(feature = "rust1", since = "1.0.0")]
#[cfg_attr(not(no_global_oom_handling), derive(Clone))]
#[derive(Debug, PartialEq, Eq)]
pub struct FromUtf8Error {
    bytes: Vec<u8>,
    error: Utf8Error,
}

/// A possible error value when converting a `String` from a UTF-16 byte slice.
///
/// This type is the error type for the [`from_utf16`] method on [`String`].
///
/// [`from_utf16`]: String::from_utf16
///
/// # Examples
///
/// ```
/// // 饾劄mu<invalid>ic
/// let v = &[0xD834, 0xDD1E, 0x006d, 0x0075,
///           0xD800, 0x0069, 0x0063];
///
/// assert!(String::from_utf16(v).is_err());
/// ```
#[stable(feature = "rust1", since = "1.0.0")]
#[derive(Debug)]
pub struct FromUtf16Error {
    kind: FromUtf16ErrorKind,
}

#[cfg_attr(no_global_oom_handling, expect(dead_code))]
#[derive(Clone, PartialEq, Eq, Debug)]
enum FromUtf16ErrorKind {
    LoneSurrogate,
    OddBytes,
}

impl String {
    /// Creates a new empty `String`.
    ///
    /// Given that the `String` is empty, this will not allocate any initial
    /// buffer. While that means that this initial operation is very
    /// inexpensive, it may cause excessive allocation later when you add
    /// data. If you have an idea of how much data the `String` will hold,
    /// consider the [`with_capacity`] method to prevent excessive
    /// re-allocation.
    ///
    /// [`with_capacity`]: String::with_capacity
    ///
    /// # Examples
    ///
    /// ```
    /// let s = String::new();
    /// ```
    #[inline]
    #[rustc_const_stable(feature = "const_string_new", since = "1.39.0")]
    #[rustc_diagnostic_item = "string_new"]
    #[stable(feature = "rust1", since = "1.0.0")]
    #[must_use]
    pub const fn new() -> String {
        String { vec: Vec::new() }
    }

    /// Creates a new empty `String` with at least the specified capacity.
    ///
    /// `String`s have an internal buffer to hold their data. The capacity is
    /// the length of that buffer, and can be queried with the [`capacity`]
    /// method. This method creates an empty `String`, but one with an initial
    /// buffer that can hold at least `capacity` bytes. This is useful when you
    /// may be appending a bunch of data to the `String`, reducing the number of
    /// reallocations it needs to do.
    ///
    /// [`capacity`]: String::capacity
    ///
    /// If the given capacity is `0`, no allocation will occur, and this method
    /// is identical to the [`new`] method.
    ///
    /// [`new`]: String::new
    ///
    /// # Panics
    ///
    /// Panics if the capacity exceeds `isize::MAX` _bytes_.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut s = String::with_capacity(10);
    ///
    /// // The String contains no chars, even though it has capacity for more
    /// assert_eq!(s.len(), 0);
    ///
    /// // These are all done without reallocating...
    /// let cap = s.capacity();
    /// for _ in 0..10 {
    ///     s.push('a');
    /// }
    ///
    /// assert_eq!(s.capacity(), cap);
    ///
    /// // ...but this may make the string reallocate
    /// s.push('a');
    /// ```
    #[cfg(not(no_global_oom_handling))]
    #[inline]
    #[stable(feature = "rust1", since = "1.0.0")]
    #[must_use]
    pub fn with_capacity(capacity: usize) -> String {
        String { vec: Vec::with_capacity(capacity) }
    }

    /// Creates a new empty `String` with at least the specified capacity.
    ///
    /// # Errors
    ///
    /// Returns [`Err`] if the capacity exceeds `isize::MAX` bytes,
    /// or if the memory allocator reports failure.
    ///
    #[inline]
    #[unstable(feature = "try_with_capacity", issue = "91913")]
    pub fn try_with_capacity(capacity: usize) -> Result<String, TryReserveError> {
        Ok(String { vec: Vec::try_with_capacity(capacity)? })
    }

    /// Converts a vector of bytes to a `String`.
    ///
    /// A string ([`String`]) is made of bytes ([`u8`]), and a vector of bytes
    /// ([`Vec<u8>`]) is made of bytes, so this function converts between the
    /// two. Not all byte slices are valid `String`s, however: `String`
    /// requires that it is valid UTF-8. `from_utf8()` checks to ensure that
    /// the bytes are valid UTF-8, and then does the conversion.
    ///
    /// If you are sure that the byte slice is valid UTF-8, and you don't want
    /// to incur the overhead of the validity check, there is an unsafe version
    /// of this function, [`from_utf8_unchecked`], which has the same behavior
    /// but skips the check.
    ///
    /// This method will take care to not copy the vector, for efficiency's
    /// sake.
    ///
    /// If you need a [`&str`] instead of a `String`, consider
    /// [`str::from_utf8`].
    ///
    /// The inverse of this method is [`into_bytes`].
    ///
    /// # Errors
    ///
    /// Returns [`Err`] if the slice is not UTF-8 with a description as to why the
    /// provided bytes are not UTF-8. The vector you moved in is also included.
    ///
    /// # Examples
    ///
    /// Basic usage:
    ///
    /// ```
    /// // some bytes, in a vector
    /// let sparkle_heart = vec![240, 159, 146, 150];
    ///
    /// // We know these bytes are valid, so we'll use `unwrap()`.
    /// let sparkle_heart = String::from_utf8(sparkle_heart).unwrap();
    ///
    /// assert_eq!("馃挅", sparkle_heart);
    /// ```
    ///
    /// Incorrect bytes:
    ///
    /// ```
    /// // some invalid bytes, in a vector
    /// let sparkle_heart = vec![0, 159, 146, 150];
    ///
    /// assert!(String::from_utf8(sparkle_heart).is_err());
    /// ```
    ///
    /// See the docs for [`FromUtf8Error`] for more details on what you can do
    /// with this error.
    ///
    /// [`from_utf8_unchecked`]: String::from_utf8_unchecked
    /// [`Vec<u8>`]: crate::vec::Vec "Vec"
    /// [`&str`]: prim@str "&str"
    /// [`into_bytes`]: String::into_bytes
    #[inline]
    #[stable(feature = "rust1", since = "1.0.0")]
    #[rustc_diagnostic_item = "string_from_utf8"]
    pub fn from_utf8(vec: Vec<u8>) -> Result<String, FromUtf8Error> {
        match str::from_utf8(&vec) {
            Ok(..) => Ok(String { vec }),
            Err(e) => Err(FromUtf8Error { bytes: vec, error: e }),
        }
    }

    /// Converts a slice of bytes to a string, including invalid characters.
    ///
    /// Strings are made of bytes ([`u8`]), and a slice of bytes
    /// ([`&[u8]`][byteslice]) is made of bytes, so this function converts
    /// between the two. Not all byte slices are valid strings, however: strings
    /// are required to be valid UTF-8. During this conversion,
    /// `from_utf8_lossy()` will replace any invalid UTF-8 sequences with
    /// [`U+FFFD REPLACEMENT CHARACTER`][U+FFFD], which looks like this: 锟�
    ///
    /// [byteslice]: prim@slice
    /// [U+FFFD]: char::REPLACEMENT_CHARACTER
    ///
    /// If you are sure that the byte slice is valid UTF-8, and you don't want
    /// to incur the overhead of the conversion, there is an unsafe version
    /// of this function, [`from_utf8_unchecked`], which has the same behavior
    /// but skips the checks.
    ///
    /// [`from_utf8_unchecked`]: String::from_utf8_unchecked
    ///
    /// This function returns a [`Cow<'a, str>`]. If our byte slice is invalid
    /// UTF-8, then we need to insert the replacement characters, which will
    /// change the size of the string, and hence, require a `String`. But if
    /// it's already valid UTF-8, we don't need a new allocation. This return
    /// type allows us to handle both cases.
    ///
    /// [`Cow<'a, str>`]: crate::borrow::Cow "borrow::Cow"
    ///
    /// # Examples
    ///
    /// Basic usage:
    ///
    /// ```
    /// // some bytes, in a vector
    /// let sparkle_heart = vec![240, 159, 146, 150];
    ///
    /// let sparkle_heart = String::from_utf8_lossy(&sparkle_heart);
    ///
    /// assert_eq!("馃挅", sparkle_heart);
    /// ```
    ///
    /// Incorrect bytes:
    ///
    /// ```
    /// // some invalid bytes
    /// let input = b"Hello \xF0\x90\x80World";
    /// let output = String::from_utf8_lossy(input);
    ///
    /// assert_eq!("Hello 锟絎orld", output);
    /// ```
    #[must_use]
    #[cfg(not(no_global_oom_handling))]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub fn from_utf8_lossy(v: &[u8]) -> Cow<'_, str> {
        let mut iter = v.utf8_chunks();

        let Some(chunk) = iter.next() else {
            return Cow::Borrowed("");
        };
        let first_valid = chunk.valid();
        if chunk.invalid().is_empty() {
            debug_assert_eq!(first_valid.len(), v.len());
            return Cow::Borrowed(first_valid);
        }

        const REPLACEMENT: &str = "\u{FFFD}";

        let mut res = String::with_capacity(v.len());
        res.push_str(first_valid);
        res.push_str(REPLACEMENT);

        for chunk in iter {
            res.push_str(chunk.valid());
            if !chunk.invalid().is_empty() {
                res.push_str(REPLACEMENT);
            }
        }

        Cow::Owned(res)
    }

    /// Converts a [`Vec<u8>`] to a `String`, substituting invalid UTF-8
    /// sequences with replacement characters.
    ///
    /// See [`from_utf8_lossy`] for more details.
    ///
    /// [`from_utf8_lossy`]: String::from_utf8_lossy
    ///
    /// Note that this function does not guarantee reuse of the original `Vec`
    /// allocation.
    ///
    /// # Examples
    ///
    /// Basic usage:
    ///
    /// ```
    /// // some bytes, in a vector
    /// let sparkle_heart = vec![240, 159, 146, 150];
    ///
    /// let sparkle_heart = String::from_utf8_lossy_owned(sparkle_heart);
    ///
    /// assert_eq!(String::from("馃挅"), sparkle_heart);
    /// ```
    ///
    /// Incorrect bytes:
    ///
    /// ```
    /// // some invalid bytes
    /// let input: Vec<u8> = b"Hello \xF0\x90\x80World".into();
    /// let output = String::from_utf8_lossy_owned(input);
    ///
    /// assert_eq!(String::from("Hello 锟絎orld"), output);
    /// ```
    #[must_use]
    #[cfg(not(no_global_oom_handling))]
    #[stable(feature = "string_from_utf8_lossy_owned", since = "1.99.0")]
    pub fn from_utf8_lossy_owned(v: Vec<u8>) -> String {
        if let Cow::Owned(string) = String::from_utf8_lossy(&v) {
            string
        } else {
            // SAFETY: `String::from_utf8_lossy`'s contract ensures that if
            // it returns a `Cow::Borrowed`, it is a valid UTF-8 string.
            // Otherwise, it returns a new allocation of an owned `String`, with
            // replacement characters for invalid sequences, which is returned
            // above.
            unsafe { String::from_utf8_unchecked(v) }
        }
    }

    /// Decode a native endian UTF-16鈥揺ncoded vector `v` into a `String`,
    /// returning [`Err`] if `v` contains any invalid data.
    ///
    /// # Examples
    ///
    /// ```
    /// // 饾劄music
    /// let v = &[0xD834, 0xDD1E, 0x006d, 0x0075,
    ///           0x0073, 0x0069, 0x0063];
    /// assert_eq!(String::from("饾劄music"),
    ///            String::from_utf16(v).unwrap());
    ///
    /// // 饾劄mu<invalid>ic
    /// let v = &[0xD834, 0xDD1E, 0x006d, 0x0075,
    ///           0xD800, 0x0069, 0x0063];
    /// assert!(String::from_utf16(v).is_err());
    /// ```
    #[cfg(not(no_global_oom_handling))]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub fn from_utf16(v: &[u16]) -> Result<String, FromUtf16Error> {
        Self::from_utf16_units(v.iter().cloned(), v.len())
    }

    /// Decodes an iterator of UTF-16 code units into a `String`, returning
    /// [`Err`] on the first lone surrogate. `capacity` should be the number of
    /// code units, which is used to preallocate the output buffer.
    // This isn't done via collect::<Result<_, _>>() for performance reasons.
    // FIXME: the function can be simplified again when #48994 is closed.
    #[cfg(not(no_global_oom_handling))]
    #[inline]
    fn from_utf16_units(
        units: impl Iterator<Item = u16>,
        capacity: usize,
    ) -> Result<String, FromUtf16Error> {
        let mut ret = String::with_capacity(capacity);
        for c in char::decode_utf16(units) {
            let Ok(c) = c else {
                return Err(FromUtf16Error { kind: FromUtf16ErrorKind::LoneSurrogate });
            };
            ret.push(c);
        }
        Ok(ret)
    }

    /// Decode a native endian UTF-16鈥揺ncoded slice `v` into a `String`,
    /// replacing invalid data with [the replacement character (`U+FFFD`)][U+FFFD].
    ///
    /// Unlike [`from_utf8_lossy`] which returns a [`Cow<'a, str>`],
    /// `from_utf16_lossy` returns a `String` since the UTF-16 to UTF-8
    /// conversion requires a memory allocation.
    ///
    /// [`from_utf8_lossy`]: String::from_utf8_lossy
    /// [`Cow<'a, str>`]: crate::borrow::Cow "borrow::Cow"
    /// [U+FFFD]: char::REPLACEMENT_CHARACTER
    ///
    /// # Examples
    ///
    /// ```
    /// // 饾劄mus<invalid>ic<invalid>
    /// let v = &[0xD834, 0xDD1E, 0x006d, 0x0075,
    ///           0x0073, 0xDD1E, 0x0069, 0x0063,
    ///           0xD834];
    ///
    /// assert_eq!(String::from("饾劄mus\u{FFFD}ic\u{FFFD}"),
    ///            String::from_utf16_lossy(v));
    /// ```
    #[cfg(not(no_global_oom_handling))]
    #[must_use]
    #[inline]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub fn from_utf16_lossy(v: &[u16]) -> String {
        char::decode_utf16(v.iter().cloned())
            .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect()
    }

    /// Decode a UTF-16LE鈥揺ncoded vector `v` into a `String`,
    /// returning [`Err`] if `v` contains any invalid data.
    ///
    /// # Examples
    ///
    /// Basic usage:
    ///
    /// ```
    /// // 饾劄music
    /// let v = &[0x34, 0xD8, 0x1E, 0xDD, 0x6d, 0x00, 0x75, 0x00,
    ///           0x73, 0x00, 0x69, 0x00, 0x63, 0x00];
    /// assert_eq!(String::from("饾劄music"),
    ///            String::from_utf16le(v).unwrap());
    ///
    /// // 饾劄mu<invalid>ic
    /// let v = &[0x34, 0xD8, 0x1E, 0xDD, 0x6d, 0x00, 0x75, 0x00,
    ///           0x00, 0xD8, 0x69, 0x00, 0x63, 0x00];
    /// assert!(String::from_utf16le(v).is_err());
    /// ```
    #[cfg(not(no_global_oom_handling))]
    #[stable(feature = "str_from_utf16_endian", since = "1.98.0")]
    pub fn from_utf16le(v: &[u8]) -> Result<String, FromUtf16Error> {
        let (chunks, []) = v.as_chunks::<2>() else {
            return Err(FromUtf16Error { kind: FromUtf16ErrorKind::OddBytes });
        };
        // ignore-tidy-undocumented-unsafe
        match (cfg!(target_endian = "little"), unsafe { v.align_to::<u16>() }) {
            (true, ([], v, [])) => Self::from_utf16(v),
            _ => {
                Self::from_utf16_units(chunks.iter().copied().map(u16::from_le_bytes), chunks.len())
            }
        }
    }

    /// Decode a UTF-16LE鈥揺ncoded slice `v` into a `String`, replacing
    /// invalid data with [the replacement character (`U+FFFD`)][U+FFFD].
    ///
    /// Unlike [`from_utf8_lossy`] which returns a [`Cow<'a, str>`],
    /// `from_utf16le_lossy` returns a `String` since the UTF-16 to UTF-8
    /// conversion requires a memory allocation.
    ///
    /// [`from_utf8_lossy`]: String::from_utf8_lossy
    /// [`Cow<'a, str>`]: crate::borrow::Cow "borrow::Cow"
    /// [U+FFFD]: char::REPLACEMENT_CHARACTER
    ///
    /// # Examples
    ///
    /// Basic usage:
    ///
    /// ```
    /// // 饾劄mus<invalid>ic<invalid>
    /// let v = &[0x34, 0xD8, 0x1E, 0xDD, 0x6d, 0x00, 0x75, 0x00,
    ///           0x73, 0x00, 0x1E, 0xDD, 0x69, 0x00, 0x63, 0x00,
    ///           0x34, 0xD8];
    ///
    /// assert_eq!(String::from("饾劄mus\u{FFFD}ic\u{FFFD}"),
    ///            String::from_utf16le_lossy(v));
    /// ```
    #[cfg(not(no_global_oom_handling))]
    #[stable(feature = "str_from_utf16_endian", since = "1.98.0")]
    pub fn from_utf16le_lossy(v: &[u8]) -> String {
        // ignore-tidy-undocumented-unsafe
        match (cfg!(target_endian = "little"), unsafe { v.align_to::<u16>() }) {
            (true, ([], v, [])) => Self::from_utf16_lossy(v),
            (true, ([], v, [_remainder])) => Self::from_utf16_lossy(v) + "\u{FFFD}",
            _ => {
                let (chunks, remainder) = v.as_chunks::<2>();
                let string = char::decode_utf16(chunks.iter().copied().map(u16::from_le_bytes))
                    .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
                    .collect();
                if remainder.is_empty() { string } else { string + "\u{FFFD}" }
            }
        }
    }

    /// Decode a UTF-16BE鈥揺ncoded vector `v` into a `String`,
    /// returning [`Err`] if `v` contains any invalid data.
    ///
    /// # Examples
    ///
    /// Basic usage:
    ///
    /// ```
    /// // 饾劄music
    /// let v = &[0xD8, 0x34, 0xDD, 0x1E, 0x00, 0x6d, 0x00, 0x75,
    ///           0x00, 0x73, 0x00, 0x69, 0x00, 0x63];
    /// assert_eq!(String::from("饾劄music"),
    ///            String::from_utf16be(v).unwrap());
    ///
    /// // 饾劄mu<invalid>ic
    /// let v = &[0xD8, 0x34, 0xDD, 0x1E, 0x00, 0x6d, 0x00, 0x75,
    ///           0xD8, 0x00, 0x00, 0x69, 0x00, 0x63];
    /// assert!(String::from_utf16be(v).is_err());
    /// ```
    #[cfg(not(no_global_oom_handling))]
    #[stable(feature = "str_from_utf16_endian", since = "1.98.0")]
    pub fn from_utf16be(v: &[u8]) -> Result<String, FromUtf16Error> {
        let (chunks, []) = v.as_chunks::<2>() else {
            return Err(FromUtf16Error { kind: FromUtf16ErrorKind::OddBytes });
        };
        // ignore-tidy-undocumented-unsafe
        match (cfg!(target_endian = "big"), unsafe { v.align_to::<u16>() }) {
            (true, ([], v, [])) => Self::from_utf16(v),
            _ => {
                Self::from_utf16_units(chunks.iter().copied().map(u16::from_be_bytes), chunks.len())
            }
        }
    }

    /// Decode a UTF-16BE鈥揺ncoded slice `v` into a `String`, replacing
    /// invalid data with [the replacement character (`U+FFFD`)][U+FFFD].
    ///
    /// Unlike [`from_utf8_lossy`] which returns a [`Cow<'a, str>`],
    /// `from_utf16le_lossy` returns a `String` since the UTF-16 to UTF-8
    /// conversion requires a memory allocation.
    ///
    /// [`from_utf8_lossy`]: String::from_utf8_lossy
    /// [`Cow<'a, str>`]: crate::borrow::Cow "borrow::Cow"
    /// [U+FFFD]: char::REPLACEMENT_CHARACTER
    ///
    /// # Examples
    ///
    /// Basic usage:
    ///
    /// ```
    /// // 饾劄mus<invalid>ic<invalid>
    /// let v = &[0xD8, 0x34, 0xDD, 0x1E, 0x00, 0x6d, 0x00, 0x75,
    ///           0x00, 0x73, 0xDD, 0x1E, 0x00, 0x69, 0x00, 0x63,
    ///           0xD8, 0x34];
    ///
    /// assert_eq!(String::from("饾劄mus\u{FFFD}ic\u{FFFD}"),
    ///            String::from_utf16be_lossy(v));
    /// ```
    #[cfg(not(no_global_oom_handling))]
    #[stable(feature = "str_from_utf16_endian", since = "1.98.0")]
    pub fn from_utf16be_lossy(v: &[u8]) -> String {
        // ignore-tidy-undocumented-unsafe
        match (cfg!(target_endian = "big"), unsafe { v.align_to::<u16>() }) {
            (true, ([], v, [])) => Self::from_utf16_lossy(v),
            (true, ([], v, [_remainder])) => Self::from_utf16_lossy(v) + "\u{FFFD}",
            _ => {
                let (chunks, remainder) = v.as_chunks::<2>();
                let string = char::decode_utf16(chunks.iter().copied().map(u16::from_be_bytes))
                    .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
                    .collect();
                if remainder.is_empty() { string } else { string + "\u{FFFD}" }
            }
        }
    }

    /// Decomposes a `String` into its raw components: `(pointer, length, capacity)`.
    ///
    /// Returns the raw pointer to the underlying data, the length of
    /// the string (in bytes), and the allocated capacity of the data
    /// (in bytes). These are the same arguments in the same order as
    /// the arguments to [`from_raw_parts`].
    ///
    /// After calling this function, the caller is responsible for the
    /// memory previously managed by the `String`. The only way to do
    /// this is to convert the raw pointer, length, and capacity back
    /// into a `String` with the [`from_raw_parts`] function, allowing
    /// the destructor to perform the cleanup.
    ///
    /// If `capacity == 0`, then `pointer` may be dangling. Otherwise,
    /// it will always be valid for reads and writes over `capacity`
    /// bytes, and point to the start of the string.
    ///
    /// [`from_raw_parts`]: String::from_raw_parts
    ///
    /// # Examples
    ///
    /// ```
    /// let s = String::from("hello");
    ///
    /// let (ptr, len, cap) = s.into_raw_parts();
    ///
    /// let rebuilt = unsafe { String::from_raw_parts(ptr, len, cap) };
    /// assert_eq!(rebuilt, "hello");
    /// ```
    #[must_use = "losing the pointer will leak memory"]
    #[stable(feature = "vec_into_raw_parts", since = "1.93.0")]
    #[inline]
    pub fn into_raw_parts(self) -> (*mut u8, usize, usize) {
        self.vec.into_raw_parts()
    }

    /// Creates a new `String` from a pointer, a length and a capacity.
    ///
    /// # Safety
    ///
    /// This is highly unsafe, due to the number of invariants that aren't
    /// checked:
    ///
    /// * all safety requirements for [`Vec::<u8>::from_raw_parts`].
    /// * all safety requirements for [`String::from_utf8_unchecked`].
    ///
    /// Violating these may cause problems like corrupting the allocator's
    /// internal data structures. For example, it is normally **not** safe to
    /// build a `String` from a pointer to a C `char` array containing UTF-8
    /// _unless_ you are certain that array was originally allocated by the
    /// Rust standard library's allocator.
    ///
    /// The ownership of `buf` is effectively transferred to the
    /// `String` which may then deallocate, reallocate or change the
    /// contents of memory pointed to by the pointer at will. Ensure
    /// that nothing else uses the pointer after calling this
    /// function.
    ///
    /// # Examples
    ///
    /// ```
    /// unsafe {
    ///     let s = String::from("hello");
    ///
    ///     // Deconstruct the String into parts.
    ///     let (ptr, len, capacity) = s.into_raw_parts();
    ///
    ///     let s = String::from_raw_parts(ptr, len, capacity);
    ///
    ///     assert_eq!(String::from("hello"), s);
    /// }
    /// ```
    #[inline]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub unsafe fn from_raw_parts(buf: *mut u8, length: usize, capacity: usize) -> String {
        // SAFETY: Upheld by caller.
        unsafe { String { vec: Vec::from_raw_parts(buf, length, capacity) } }
    }

    /// Converts a vector of bytes to a `String` without checking that the
    /// string contains valid UTF-8.
    ///
    /// See the safe version, [`from_utf8`], for more details.
    ///
    /// [`from_utf8`]: String::from_utf8
    ///
    /// # Safety
    ///
    /// This function is unsafe because it does not check that the bytes passed
    /// to it are valid UTF-8. If this constraint is violated, it may cause
    /// memory unsafety issues with future users of the `String`, as the rest of
    /// the standard library assumes that `String`s are valid UTF-8.
    ///
    /// # Examples
    ///
    /// ```
    /// // some bytes, in a vector
    /// let sparkle_heart = vec![240, 159, 146, 150];
    ///
    /// let sparkle_heart = unsafe {
    ///     String::from_utf8_unchecked(sparkle_heart)
    /// };
    ///
    /// assert_eq!("馃挅", sparkle_heart);
    /// ```
    #[inline]
    #[must_use]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub unsafe fn from_utf8_unchecked(bytes: Vec<u8>) -> String {
        String { vec: bytes }
    }

    /// Converts a `String` into a byte vector.
    ///
    /// This consumes the `String`, so we do not need to copy its contents.
    ///
    /// # Examples
    ///
    /// ```
    /// let s = String::from("hello");
    /// let bytes = s.into_bytes();
    ///
    /// assert_eq!(&[104, 101, 108, 108, 111][..], &bytes[..]);
    /// ```
    #[inline]
    #[must_use = "`self` will be dropped if the result is not used"]
    #[stable(feature = "rust1", since = "1.0.0")]
    #[rustc_const_stable(feature = "const_vec_string_slice", since = "1.87.0")]
    #[rustc_allow_const_fn_unstable(const_precise_live_drops)]
    pub const fn into_bytes(self) -> Vec<u8> {
        self.vec
    }

    /// Extracts a string slice containing the entire `String`.
    ///
    /// # Examples
    ///
    /// ```
    /// let s = String::from("foo");
    ///
    /// assert_eq!("foo", s.as_str());
    /// ```
    #[inline]
    #[must_use]
    #[stable(feature = "string_as_str", since = "1.7.0")]
    #[rustc_diagnostic_item = "string_as_str"]
    #[rustc_const_stable(feature = "const_vec_string_slice", since = "1.87.0")]
    pub const fn as_str(&self) -> &str {
        // SAFETY: String contents are stipulated to be valid UTF-8, invalid contents are an error
        // at construction.
        unsafe { str::from_utf8_unchecked(self.vec.as_slice()) }
    }

    /// Converts a `String` into a mutable string slice.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut s = String::from("foobar");
    /// let s_mut_str = s.as_mut_str();
    ///
    /// s_mut_str.make_ascii_uppercase();
    ///
    /// assert_eq!("FOOBAR", s_mut_str);
    /// ```
    #[inline]
    #[must_use]
    #[stable(feature = "string_as_str", since = "1.7.0")]
    #[rustc_diagnostic_item = "string_as_mut_str"]
    #[rustc_const_stable(feature = "const_vec_string_slice", since = "1.87.0")]
    pub const fn as_mut_str(&mut self) -> &mut str {
        // SAFETY: String contents are stipulated to be valid UTF-8, invalid contents are an error
        // at construction.
        unsafe { str::from_utf8_unchecked_mut(self.vec.as_mut_slice()) }
    }

    /// Appends a given string slice onto the end of this `String`.
    ///
    /// # Panics
    ///
    /// Panics if the new capacity exceeds `isize::MAX` _bytes_.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut s = String::from("foo");
    ///
    /// s.push_str("bar");
    ///
    /// assert_eq!("foobar", s);
    /// ```
    #[cfg(not(no_global_oom_handling))]
    #[inline]
    #[stable(feature = "rust1", since = "1.0.0")]
    #[rustc_confusables("append", "push")]
    #[rustc_diagnostic_item = "string_push_str"]
    pub fn push_str(&mut self, string: &str) {
        self.vec.extend_from_slice(string.as_bytes())
    }

    /// Appends a given string slice onto the end of this `String`, returning
    /// [`TryReserveError`] otherwise.
    #[cfg_attr(
        not(no_global_oom_handling),
        expect(
            dead_code,
            reason = "currently only used in IO module when global OOM handling is disabled"
        )
    )]
    pub(crate) fn try_push_str(&mut self, string: &str) -> Result<(), TryReserveError> {
        self.vec.try_extend_from_slice_of_bytes(string.as_bytes())
    }

    #[cfg(not(no_global_oom_handling))]
    #[inline]
    fn push_str_slice(&mut self, slice: &[&str]) {
        // use saturating arithmetic to ensure that in the case of an overflow, reserve() throws OOM
        let additional: Saturating<usize> = slice.iter().map(|x| Saturating(x.len())).sum();
        self.reserve(additional.0);
        let (ptr, len, cap) = core::mem::take(self).into_raw_parts();
        // ignore-tidy-undocumented-unsafe
        unsafe {
            let mut dst = ptr.add(len);
            for new in slice {
                core::ptr::copy_nonoverlapping(new.as_ptr(), dst, new.len());
                dst = dst.add(new.len());
            }
            *self = String::from_raw_parts(ptr, len + additional.0, cap);
        }
    }

    /// Copies elements from `src` range to the end of the string.
    ///
    /// # Panics
    ///
    /// Panics if the range has `start_bound > end_bound`, if the range is
    /// bounded on either end and does not lie on a [`char`] boundary, or if the
    /// new capacity exceeds `isize::MAX` bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut string = String::from("abcde");
    ///
    /// string.extend_from_within(2..);
    /// assert_eq!(string, "abcdecde");
    ///
    /// string.extend_from_within(..2);
    /// assert_eq!(string, "abcdecdeab");
    ///
    /// string.extend_from_within(4..8);
    /// assert_eq!(string, "abcdecdeabecde");
    /// ```
    #[cfg(not(no_global_oom_handling))]
    #[stable(feature = "string_extend_from_within", since = "1.87.0")]
    #[track_caller]
    pub fn extend_from_within<R>(&mut self, src: R)
    where
        R: RangeBounds<usize>,
    {
        let src @ Range { start, end } = slice::range(src, ..self.len());

        assert!(self.is_char_boundary(start));
        assert!(self.is_char_boundary(end));

        self.vec.extend_from_within(src);
    }

    /// Returns this `String`'s capacity, in bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// let s = String::with_capacity(10);
    ///
    /// assert!(s.capacity() >= 10);
    /// ```
    #[inline]
    #[must_use]
    #[stable(feature = "rust1", since = "1.0.0")]
    #[rustc_const_stable(feature = "const_vec_string_slice", since = "1.87.0")]
    pub const fn capacity(&self) -> usize {
        self.vec.capacity()
    }

    /// Reserves capacity for at least `additional` bytes more than the
    /// current length. The allocator may reserve more space to speculatively
    /// avoid frequent allocations. After calling `reserve`,
    /// capacity will be greater than or equal to `self.len() + additional`.
    /// Does nothing if capacity is already sufficient.
    ///
    /// # Panics
    ///
    /// Panics if the new capacity exceeds `isize::MAX` _bytes_.
    ///
    /// # Examples
    ///
    /// Basic usage:
    ///
    /// ```
    /// let mut s = String::new();
    ///
    /// s.reserve(10);
    ///
    /// assert!(s.capacity() >= 10);
    /// ```
    ///
    /// This might not actually increase the capacity:
    ///
    /// ```
    /// let mut s = String::with_capacity(10);
    /// s.push('a');
    /// s.push('b');
    ///
    /// // s now has a length of 2 and a capacity of at least 10
    /// let capacity = s.capacity();
    /// assert_eq!(2, s.len());
    /// assert!(capacity >= 10);
    ///
    /// // Since we already have at least an extra 8 capacity, calling this...
    /// s.reserve(8);
    ///
    /// // ... doesn't actually increase.
    /// assert_eq!(capacity, s.capacity());
    /// ```
    #[cfg(not(no_global_oom_handling))]
    #[inline]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub fn reserve(&mut self, additional: usize) {
        self.vec.reserve(additional)
    }

    /// Reserves the minimum capacity for at least `additional` bytes more than
    /// the current length. Unlike [`reserve`], this will not
    /// deliberately over-allocate to speculatively avoid frequent allocations.
    /// After calling `reserve_exact`, capacity will be greater than or equal to
    /// `self.len() + additional`. Does nothing if the capacity is already
    /// sufficient.
    ///
    /// [`reserve`]: String::reserve
    ///
    /// # Panics
    ///
    /// Panics if the new capacity exceeds `isize::MAX` _bytes_.
    ///
    /// # Examples
    ///
    /// Basic usage:
    ///
    /// ```
    /// let mut s = String::new();
    ///
    /// s.reserve_exact(10);
    ///
    /// assert!(s.capacity() >= 10);
    /// ```
    ///
    /// This might not actually increase the capacity:
    ///
    /// ```
    /// let mut s = String::with_capacity(10);
    /// s.push('a');
    /// s.push('b');
    ///
    /// // s now has a length of 2 and a capacity of at least 10
    /// let capacity = s.capacity();
    /// assert_eq!(2, s.len());
    /// assert!(capacity >= 10);
    ///
    /// // Since we already have at least an extra 8 capacity, calling this...
    /// s.reserve_exact(8);
    ///
    /// // ... doesn't actually increase.
    /// assert_eq!(capacity, s.capacity());
    /// ```
    #[cfg(not(no_global_oom_handling))]
    #[inline]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub fn reserve_exact(&mut self, additional: usize) {
        self.vec.reserve_exact(additional)
    }

    /// Tries to reserve capacity for at least `additional` bytes more than the
    /// current length. The allocator may reserve more space to speculatively
    /// avoid frequent allocations. After calling `try_reserve`, capacity will be
    /// greater than or equal to `self.len() + additional` if it returns
    /// `Ok(())`. Does nothing if capacity is already sufficient. This method
    /// preserves the contents even if an error occurs.
    ///
    /// # Errors
    ///
    /// If the capacity overflows, or the allocator reports a failure, then an error
    /// is returned.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::collections::TryReserveError;
    ///
    /// fn process_data(data: &str) -> Result<String, TryReserveError> {
    ///     let mut output = String::new();
    ///
    ///     // Pre-reserve the memory, exiting if we can't
    ///     output.try_reserve(data.len())?;
    ///
    ///     // Now we know this can't OOM in the middle of our complex work
    ///     output.push_str(data);
    ///
    ///     Ok(output)
    /// }
    /// # process_data("rust").expect("reserving capacity for 12 bytes should never fail");
    /// ```
    #[stable(feature = "try_reserve", since = "1.57.0")]
    pub fn try_reserve(&mut self, additional: usize) -> Result<(), TryReserveError> {
        self.vec.try_reserve(additional)
    }

    /// Tries to reserve the minimum capacity for at least `additional` bytes
    /// more than the current length. Unlike [`try_reserve`], this will not
    /// deliberately over-allocate to speculatively avoid frequent allocations.
    /// After calling `try_reserve_exact`, capacity will be greater than or
    /// equal to `self.len() + additional` if it returns `Ok(())`.
    /// Does nothing if the capacity is already sufficient.
    ///
    /// Note that the allocator may give the collection more space than it
    /// requests. Therefore, capacity can not be relied upon to be precisely
    /// minimal. Prefer [`try_reserve`] if future insertions are expected.
    ///
    /// [`try_reserve`]: String::try_reserve
    ///
    /// # Errors
    ///
    /// If the capacity overflows, or the allocator reports a failure, then an error
    /// is returned.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::collections::TryReserveError;
    ///
    /// fn process_data(data: &str) -> Result<String, TryReserveError> {
    ///     let mut output = String::new();
    ///
    ///     // Pre-reserve the memory, exiting if we can't
    ///     output.try_reserve_exact(data.len())?;
    ///
    ///     // Now we know this can't OOM in the middle of our complex work
    ///     output.push_str(data);
    ///
    ///     Ok(output)
    /// }
    /// # process_data("rust").expect("reserving capacity for 12 bytes should never fail");
    /// ```
    #[stable(feature = "try_reserve", since = "1.57.0")]
    pub fn try_reserve_exact(&mut self, additional: usize) -> Result<(), TryReserveError> {
        self.vec.try_reserve_exact(additional)
    }

    /// Shrinks the capacity of this `String` to match its length.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut s = String::from("foo");
    ///
    /// s.reserve(100);
    /// assert!(s.capacity() >= 100);
    ///
    /// s.shrink_to_fit();
    /// assert_eq!(3, s.capacity());
    /// ```
    #[cfg(not(no_global_oom_handling))]
    #[inline]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub fn shrink_to_fit(&mut self) {
        self.vec.shrink_to_fit()
    }

    /// Shrinks the capacity of this `String` with a lower bound.
    ///
    /// The capacity will remain at least as large as both the length
    /// and the supplied value.
    ///
    /// If the current capacity is less than the lower limit, this is a no-op.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut s = String::from("foo");
    ///
    /// s.reserve(100);
    /// assert!(s.capacity() >= 100);
    ///
    /// s.shrink_to(10);
    /// assert!(s.capacity() >= 10);
    /// s.shrink_to(0);
    /// assert!(s.capacity() >= 3);
    /// ```
    #[cfg(not(no_global_oom_handling))]
    #[inline]
    #[stable(feature = "shrink_to", since = "1.56.0")]
    pub fn shrink_to(&mut self, min_capacity: usize) {
        self.vec.shrink_to(min_capacity)
    }

    /// Appends the given [`char`] to the end of this `String`.
    ///
    /// # Panics
    ///
    /// Panics if the new capacity exceeds `isize::MAX` _bytes_.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut s = String::from("abc");
    ///
    /// s.push('1');
    /// s.push('2');
    /// s.push('3');
    ///
    /// assert_eq!("abc123", s);
    /// ```
    #[cfg(not(no_global_oom_handling))]
    #[inline]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub fn push(&mut self, ch: char) {
        let len = self.len();
        let ch_len = ch.len_utf8();
        self.reserve(ch_len);

        // SAFETY: Just reserved capacity for at least the length needed to encode `ch`.
        unsafe {
            core::char::encode_utf8_raw_unchecked(ch as u32, self.vec.as_mut_ptr().add(len));
            self.vec.set_len(len + ch_len);
        }
    }

    /// Returns a byte slice of this `String`'s contents.
    ///
    /// The inverse of this method is [`from_utf8`].
    ///
    /// [`from_utf8`]: String::from_utf8
    ///
    /// # Examples
    ///
    /// ```
    /// let s = String::from("hello");
    ///
    /// assert_eq!(&[104, 101, 108, 108, 111], s.as_bytes());
    /// ```
    #[inline]
    #[must_use]
    #[stable(feature = "rust1", since = "1.0.0")]
    #[rustc_const_stable(feature = "const_vec_string_slice", since = "1.87.0")]
    pub const fn as_bytes(&self) -> &[u8] {
        self.vec.as_slice()
    }

    /// Shortens this `String` to the specified length.
    ///
    /// If `new_len` is greater than or equal to the string's current length, this has no
    /// effect.
    ///
    /// Note that this method has no effect on the allocated capacity
    /// of the string
    ///
    /// # Panics
    ///
    /// Panics if `new_len` does not lie on a [`char`] boundary.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut s = String::from("hello");
    ///
    /// s.truncate(2);
    ///
    /// assert_eq!("he", s);
    /// ```
    #[inline]
    #[stable(feature = "rust1", since = "1.0.0")]
    #[track_caller]
    pub fn truncate(&mut self, new_len: usize) {
        if new_len <= self.len() {
            assert!(self.is_char_boundary(new_len));
            self.vec.truncate(new_len)
        }
    }

    /// Removes the last character from the string buffer and returns it.
    ///
    /// Returns [`None`] if this `String` is empty.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut s = String::from("ab膷");
    ///
    /// assert_eq!(s.pop(), Some('膷'));
    /// assert_eq!(s.pop(), Some('b'));
    /// assert_eq!(s.pop(), Some('a'));
    ///
    /// assert_eq!(s.pop(), None);
    /// ```
    #[inline]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub fn pop(&mut self) -> Option<char> {
        let ch = self.chars().rev().next()?;
        let newlen = self.len() - ch.len_utf8();
        // ignore-tidy-undocumented-unsafe
        unsafe {
            self.vec.set_len(newlen);
        }
        Some(ch)
    }

    /// Removes a [`char`] from this `String` at byte position `idx` and returns it.
    ///
    /// Copies all bytes after the removed char to new positions.
    ///
    /// Note that calling this in a loop can result in quadratic behavior.
    ///
    /// # Panics
    ///
    /// Panics if `idx` is larger than or equal to the `String`'s length,
    /// or if it does not lie on a [`char`] boundary.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut s = String::from("ab莽");
    ///
    /// assert_eq!(s.remove(0), 'a');
    /// assert_eq!(s.remove(1), '莽');
    /// assert_eq!(s.remove(0), 'b');
    /// ```
    #[inline]
    #[stable(feature = "rust1", since = "1.0.0")]
    #[track_caller]
    #[rustc_confusables("delete", "take")]
    pub fn remove(&mut self, idx: usize) -> char {
        let ch = match self[idx..].chars().next() {
            Some(ch) => ch,
            None => panic!("cannot remove a char from the end of a string"),
        };

        let next = idx + ch.len_utf8();
        let len = self.len();
        // ignore-tidy-undocumented-unsafe
        unsafe {
            ptr::copy(self.vec.as_ptr().add(next), self.vec.as_mut_ptr().add(idx), len - next);
            self.vec.set_len(len - (next - idx));
        }
        ch
    }

    /// Remove all matches of pattern `pat` in the `String`.
    ///
    /// # Examples
    ///
    /// ```
    /// #![feature(string_remove_matches)]
    /// let mut s = String::from("Trees are not green, the sky is not blue.");
    /// s.remove_matches("not ");
    /// assert_eq!("Trees are green, the sky is blue.", s);
    /// ```
    ///
    /// Matches will be detected and removed iteratively, so in cases where
    /// patterns overlap, only the first pattern will be removed:
    ///
    /// ```
    /// #![feature(string_remove_matches)]
    /// let mut s = String::from("banana");
    /// s.remove_matches("ana");
    /// assert_eq!("bna", s);
    /// ```
    #[cfg(not(no_global_oom_handling))]
    #[unstable(feature = "string_remove_matches", issue = "72826")]
    pub fn remove_matches<P: Pattern>(&mut self, pat: P) {
        use core::str::pattern::Searcher;

        let rejections = {
            let mut searcher = pat.into_searcher(self);
            // Per Searcher::next:
            //
            // A Match result needs to contain the whole matched pattern,
            // however Reject results may be split up into arbitrary many
            // adjacent fragments. Both ranges may have zero length.
            //
            // In practice the implementation of Searcher::next_match tends to
            // be more efficient, so we use it here and do some work to invert
            // matches into rejections since that's what we want to copy below.
            let mut front = 0;
            let rejections: Vec<_> = from_fn(|| {
                let (start, end) = searcher.next_match()?;
                let prev_front = front;
                front = end;
                Some((prev_front, start))
            })
            .collect();
            rejections.into_iter().chain(core::iter::once((front, self.len())))
        };

        let mut len = 0;
        let ptr = self.vec.as_mut_ptr();

        for (start, end) in rejections {
            let count = end - start;
            if start != len {
                // SAFETY: per Searcher::next:
                //
                // The stream of Match and Reject values up to a Done will
                // contain index ranges that are adjacent, non-overlapping,
                // covering the whole haystack, and laying on utf8
                // boundaries.
                unsafe {
                    ptr::copy(ptr.add(start), ptr.add(len), count);
                }
            }
            len += count;
        }

        // ignore-tidy-undocumented-unsafe
        unsafe {
            self.vec.set_len(len);
        }
    }

    /// Retains only the characters specified by the predicate.
    ///
    /// In other words, remove all characters `c` such that `f(c)` returns `false`.
    /// This method operates in place, visiting each character exactly once in the
    /// original order, and preserves the order of the retained characters.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut s = String::from("f_o_ob_ar");
    ///
    /// s.retain(|c| c != '_');
    ///
    /// assert_eq!(s, "foobar");
    /// ```
    ///
    /// Because the elements are visited exactly once in the original order,
    /// external state may be used to decide which elements to keep.
    ///
    /// ```
    /// let mut s = String::from("abcde");
    /// let keep = [false, true, true, false, true];
    /// let mut iter = keep.iter();
    /// s.retain(|_| *iter.next().unwrap());
    /// assert_eq!(s, "bce");
    /// ```
    #[inline]
    #[stable(feature = "string_retain", since = "1.26.0")]
    pub fn retain<F>(&mut self, mut f: F)
    where
        F: FnMut(char) -> bool,
    {
        let len = self.len();
        if len == 0 {
            // Explicit check results in better optimization
            return;
        }

        struct PanicGuard<'a> {
            s: &'a mut String,
            write: usize,
        }

        impl Drop for PanicGuard<'_> {
            fn drop(&mut self) {
                debug_assert!(self.write <= self.s.len());
                debug_assert!(str::from_utf8(&self.s.vec[..self.write]).is_ok());
                // SAFETY: Restore the string length to the number of bytes written so far.
                unsafe { self.s.vec.set_len(self.write) }
            }
        }

        // Fast path: find the first character that should be removed or return early.
        let mut chars = self.char_indices();
        let (mut read, write) = loop {
            let Some((idx, ch)) = chars.next() else { return };
            if hint::unlikely(!f(ch)) {
                break (idx + ch.len_utf8(), idx);
            }
        };
        drop(chars);

        // Slow path: at least one character is going to be removed.
        let mut g = PanicGuard { s: self, write };
        while read < len {
            // SAFETY: `read` is within bound because `read` < `len`, so taking
            // a slice with `len` is safe.
            let ch = unsafe { g.s.get_unchecked(read..len).chars().next().unwrap_unchecked() };
            let ch_len = ch.len_utf8();
            if f(ch) {
                // SAFETY: `read` is on a char boundary, as guaranteed above; `g.write` is
                // within bounds because it is always behind `read`.
                unsafe {
                    let ptr = g.s.vec.as_mut_ptr();
                    ptr::copy(ptr.add(read), ptr.add(g.write), ch_len);
                }
                g.write += ch_len;
            }
            read += ch_len;
        }

        // All bytes processed; commit the final length by dropping the guard.
        drop(g);
    }

    /// Inserts a character into this `String` at byte position `idx`.
    ///
    /// Reallocates if `self.capacity()` is insufficient, which may involve copying all
    /// `self.capacity()` bytes. Makes space for the insertion by copying all bytes of
    /// `&self[idx..]` to new positions.
    ///
    /// Note that calling this in a loop can result in quadratic behavior.
    ///
    /// # Panics
    ///
    /// Panics if `idx` is larger than the `String`'s length, or if it does not
    /// lie on a [`char`] boundary.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut s = String::with_capacity(3);
    ///
    /// s.insert(0, 'f');
    /// s.insert(1, 'o');
    /// s.insert(2, 'o');
    ///
    /// assert_eq!("foo", s);
    /// ```
    #[cfg(not(no_global_oom_handling))]
    #[inline]
    #[track_caller]
    #[stable(feature = "rust1", since = "1.0.0")]
    #[rustc_confusables("set")]
    pub fn insert(&mut self, idx: usize, ch: char) {
        assert!(self.is_char_boundary(idx));

        let len = self.len();
        let ch_len = ch.len_utf8();
        self.reserve(ch_len);

        // SAFETY: Move the bytes starting from `idx` to their new location `ch_len`
        // bytes ahead. This is safe because sufficient capacity was reserved, and `idx`
        // is a char boundary.
        unsafe {
            ptr::copy(
                self.vec.as_ptr().add(idx),
                self.vec.as_mut_ptr().add(idx + ch_len),
                len - idx,
            );
        }

        // SAFETY: Encode the character into the vacated region if `idx != len`,
        // or into the uninitialized spare capacity otherwise.
        unsafe {
            core::char::encode_utf8_raw_unchecked(ch as u32, self.vec.as_mut_ptr().add(idx));
        }

        // SAFETY: Update the length to include the newly added bytes.
        unsafe {
            self.vec.set_len(len + ch_len);
        }
    }

    /// Inserts a string slice into this `String` at byte position `idx`.
    ///
    /// Reallocates if `self.capacity()` is insufficient, which may involve copying all
    /// `self.capacity()` bytes. Makes space for the insertion by copying all bytes of
    /// `&self[idx..]` to new positions.
    ///
    /// Note that calling this in a loop can result in quadratic behavior.
    ///
    /// # Panics
    ///
    /// Panics if `idx` is larger than the `String`'s length, or if it does not
    /// lie on a [`char`] boundary.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut s = String::from("bar");
    ///
    /// s.insert_str(0, "foo");
    ///
    /// assert_eq!("foobar", s);
    /// ```
    #[cfg(not(no_global_oom_handling))]
    #[inline]
    #[track_caller]
    #[stable(feature = "insert_str", since = "1.16.0")]
    #[rustc_diagnostic_item = "string_insert_str"]
    pub fn insert_str(&mut self, idx: usize, string: &str) {
        assert!(self.is_char_boundary(idx));

        let len = self.len();
        let amt = string.len();
        self.reserve(amt);

        // SAFETY: Move the bytes starting from `idx` to their new location `amt` bytes
        // ahead. This is safe because sufficient capacity was just reserved, and `idx`
        // is a char boundary.
        unsafe {
            ptr::copy(self.vec.as_ptr().add(idx), self.vec.as_mut_ptr().add(idx + amt), len - idx);
        }

        // SAFETY: Copy the new string slice into the vacated region if `idx != len`,
        // or into the uninitialized spare capacity otherwise. The borrow checker
        // ensures that the source and destination do not overlap.
        unsafe {
            ptr::copy_nonoverlapping(string.as_ptr(), self.vec.as_mut_ptr().add(idx), amt);
        }

        // SAFETY: Update the length to include the newly added bytes.
        unsafe {
            self.vec.set_len(len + amt);
        }
    }

    /// Returns a mutable reference to the contents of this `String`.
    ///
    /// # Safety
    ///
    /// This function is unsafe because the returned `&mut Vec` allows writing
    /// bytes which are not valid UTF-8. If this constraint is violated, using
    /// the original `String` after dropping the `&mut Vec` may violate memory
    /// safety, as the rest of the standard library assumes that `String`s are
    /// valid UTF-8.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut s = String::from("hello");
    ///
    /// unsafe {
    ///     let vec = s.as_mut_vec();
    ///     assert_eq!(&[104, 101, 108, 108, 111][..], &vec[..]);
    ///
    ///     vec.reverse();
    /// }
    /// assert_eq!(s, "olleh");
    /// ```
    #[inline]
    #[stable(feature = "rust1", since = "1.0.0")]
    #[rustc_const_stable(feature = "const_vec_string_slice", since = "1.87.0")]
    pub const unsafe fn as_mut_vec(&mut self) -> &mut Vec<u8> {
        &mut self.vec
    }

    /// Returns the length of this `String`, in bytes, not [`char`]s or
    /// graphemes. In other words, it might not be what a human considers the
    /// length of the string.
    ///
    /// # Examples
    ///
    /// ```
    /// let a = String::from("foo");
    /// assert_eq!(a.len(), 3);
    ///
    /// let fancy_f = String::from("茠oo");
    /// assert_eq!(fancy_f.len(), 4);
    /// assert_eq!(fancy_f.chars().count(), 3);
    /// ```
    #[inline]
    #[must_use]
    #[stable(feature = "rust1", since = "1.0.0")]
    #[rustc_const_stable(feature = "const_vec_string_slice", since = "1.87.0")]
    #[rustc_confusables("length", "size")]
    #[rustc_no_implicit_autorefs]
    pub const fn len(&self) -> usize {
        self.vec.len()
    }

    /// Returns `true` if this `String` has a length of zero, and `false` otherwise.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut v = String::new();
    /// assert!(v.is_empty());
    ///
    /// v.push('a');
    /// assert!(!v.is_empty());
    /// ```
    #[inline]
    #[must_use]
    #[stable(feature = "rust1", since = "1.0.0")]
    #[rustc_const_stable(feature = "const_vec_string_slice", since = "1.87.0")]
    #[rustc_no_implicit_autorefs]
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Splits the string into two at the given byte index.
    ///
    /// Returns a newly allocated `String`. `self` contains bytes `[0, at)`, and
    /// the returned `String` contains bytes `[at, len)`. `at` must be on the
    /// boundary of a UTF-8 code point.
    ///
    /// Note that the capacity of `self` does not change.
    ///
    /// # Panics
    ///
    /// Panics if `at` is not on a `UTF-8` code point boundary, or if it is beyond the last
    /// code point of the string.
    ///
    /// # Examples
    ///
    /// ```
    /// # fn main() {
    /// let mut hello = String::from("Hello, World!");
    /// let world = hello.split_off(7);
    /// assert_eq!(hello, "Hello, ");
    /// assert_eq!(world, "World!");
    /// # }
    /// ```
    #[cfg(not(no_global_oom_handling))]
    #[inline]
    #[track_caller]
    #[stable(feature = "string_split_off", since = "1.16.0")]
    #[must_use = "use `.truncate()` if you don't need the other half"]
    pub fn split_off(&mut self, at: usize) -> String {
        assert!(self.is_char_boundary(at));
        let other = self.vec.split_off(at);
        // ignore-tidy-undocumented-unsafe
        unsafe { String::from_utf8_unchecked(other) }
    }

    /// Truncates this `String`, removing all contents.
    ///
    /// While this means the `String` will have a length of zero, it does not
    /// touch its capacity.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut s = String::from("foo");
    ///
    /// s.clear();
    ///
    /// assert!(s.is_empty());
    /// assert_eq!(0, s.len());
    /// assert_eq!(3, s.capacity());
    /// ```
    #[inline]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub fn clear(&mut self) {
        self.vec.clear()
    }

    /// Removes the specified range from the string in bulk, returning all
    /// removed characters as an iterator.
    ///
    /// The returned iterator keeps a mutable borrow on the string to optimize
    /// its implementation.
    ///
    /// # Panics
    ///
    /// Panics if the range has `start_bound > end_bound`, or, if the range is
    /// bounded on either end and does not lie on a [`char`] boundary.
    ///
    /// # Leaking
    ///
    /// If the returned iterator goes out of scope without being dropped (due to
    /// [`core::mem::forget`], for example), the string may still contain a copy
    /// of any drained characters, or may have lost characters arbitrarily,
    /// including characters outside the range.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut s = String::from("伪 is alpha, 尾 is beta");
    /// let beta_offset = s.find('尾').unwrap_or(s.len());
    ///
    /// // Remove the range up until the 尾 from the string
    /// let t: String = s.drain(..beta_offset).collect();
    /// assert_eq!(t, "伪 is alpha, ");
    /// assert_eq!(s, "尾 is beta");
    ///
    /// // A full range clears the string, like `clear()` does
    /// s.drain(..);
    /// assert_eq!(s, "");
    /// ```
    #[stable(feature = "drain", since = "1.6.0")]
    #[track_caller]
    pub fn drain<R>(&mut self, range: R) -> Drain<'_>
    where
        R: RangeBounds<usize>,
    {
        // Memory safety
        //
        // The String version of Drain does not have the memory safety issues
        // of the vector version. The data is just plain bytes.
        // Because the range removal happens in Drop, if the Drain iterator is leaked,
        // the removal will not happen.
        let Range { start, end } = slice::range(range, ..self.len());
        assert!(self.is_char_boundary(start));
        assert!(self.is_char_boundary(end));

        // Take out two simultaneous borrows. The &mut String won't be accessed
        // until iteration is over, in Drop.
        let self_ptr = self as *mut _;
        // SAFETY: `slice::range` and `is_char_boundary` do the appropriate bounds checks.
        let chars_iter = unsafe { self.get_unchecked(start..end) }.chars();

        Drain { start, end, iter: chars_iter, string: self_ptr }
    }

    /// Converts a `String` into an iterator over the [`char`]s of the string.
    ///
    /// As a string consists of valid UTF-8, we can iterate through a string
    /// by [`char`]. This method returns such an iterator.
    ///
    /// It's important to remember that [`char`] represents a Unicode Scalar
    /// Value, and might not match your idea of what a 'character' is. Iteration
    /// over grapheme clusters may be what you actually want. That functionality
    /// is not provided by Rust's standard library, check crates.io instead.
    ///
    /// # Examples
    ///
    /// Basic usage:
    ///
    /// ```
    /// #![feature(string_into_chars)]
    ///
    /// let word = String::from("goodbye");
    ///
    /// let mut chars = word.into_chars();
    ///
    /// assert_eq!(Some('g'), chars.next());
    /// assert_eq!(Some('o'), chars.next());
    /// assert_eq!(Some('o'), chars.next());
    /// assert_eq!(Some('d'), chars.next());
    /// assert_eq!(Some('b'), chars.next());
    /// assert_eq!(Some('y'), chars.next());
    /// assert_eq!(Some('e'), chars.next());
    ///
    /// assert_eq!(None, chars.next());
    /// ```
    ///
    /// Remember, [`char`]s might not match your intuition about characters:
    ///
    /// ```
    /// #![feature(string_into_chars)]
    ///
    /// let y = String::from("y虇");
    ///
    /// let mut chars = y.into_chars();
    ///
    /// assert_eq!(Some('y'), chars.next()); // not 'y虇'
    /// assert_eq!(Some('\u{0306}'), chars.next());
    ///
    /// assert_eq!(None, chars.next());
    /// ```
    ///
    /// [`char`]: prim@char
    #[inline]
    #[must_use = "`self` will be dropped if the result is not used"]
    #[unstable(feature = "string_into_chars", issue = "133125")]
    pub fn into_chars(self) -> IntoChars {
        IntoChars { bytes: self.into_bytes().into_iter() }
    }

    /// Removes the specified range in the string,
    /// and replaces it with the given string.
    /// The given string doesn't need to be the same length as the range.
    ///
    /// # Panics
    ///
    /// Panics if the range has `start_bound > end_bound`, or, if the range is
    /// bounded on either end and does not lie on a [`char`] boundary.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut s = String::from("伪 is alpha, 尾 is beta");
    /// let beta_offset = s.find('尾').unwrap_or(s.len());
    ///
    /// // Replace the range up until the 尾 from the string
    /// s.replace_range(..beta_offset, "螒 is capital alpha; ");
    /// assert_eq!(s, "螒 is capital alpha; 尾 is beta");
    /// ```
    #[cfg(not(no_global_oom_handling))]
    #[stable(feature = "splice", since = "1.27.0")]
    #[track_caller]
    pub fn replace_range<R>(&mut self, range: R, replace_with: &str)
    where
        R: RangeBounds<usize>,
    {
        // We avoid #81138 (nondeterministic RangeBounds impls) because we only use `range` once, here.
        let checked_range = slice::range(range, ..self.len());

        assert!(
            self.is_char_boundary(checked_range.start),
            "start of range should be a character boundary"
        );
        assert!(
            self.is_char_boundary(checked_range.end),
            "end of range should be a character boundary"
        );

        if replace_with.len() > checked_range.len() {
            self.reserve(replace_with.len() - checked_range.len());
        }
        // SAFETY: We ensure that we're not replacing across a char boundary and
        // that the new contents are valid UTF-8. The only potentially-unsound
        // unwind from `splice` that would leave the string in an invalid state
        // would be from an error growing the allocation, which we protect against
        // by reserving it preemptively.
        unsafe { self.as_mut_vec() }.splice(checked_range, replace_with.bytes());
    }

    /// Replaces the leftmost occurrence of a pattern with another string, in-place.
    ///
    /// This method can be preferred over [`string = string.replacen(..., 1);`][replacen],
    /// as it can use the `String`'s existing capacity to prevent a reallocation if
    /// sufficient space is available.
    ///
    /// # Examples
    ///
    /// Basic usage:
    ///
    /// ```
    /// #![feature(string_replace_in_place)]
    ///
    /// let mut s = String::from("Test Results: 鉂屸潓鉂�");
    ///
    /// // Replace the leftmost 鉂� with a 鉁�
    /// s.replace_first('鉂�', "鉁�");
    /// assert_eq!(s, "Test Results: 鉁呪潓鉂�");
    /// ```
    ///
    /// [replacen]: ../../std/primitive.str.html#method.replacen
    #[cfg(not(no_global_oom_handling))]
    #[unstable(feature = "string_replace_in_place", issue = "147949")]
    pub fn replace_first<P: Pattern>(&mut self, from: P, to: &str) {
        let range = match self.match_indices(from).next() {
            Some((start, match_str)) => start..start + match_str.len(),
            None => return,
        };

        self.replace_range(range, to);
    }

    /// Replaces the rightmost occurrence of a pattern with another string, in-place.
    ///
    /// # Examples
    ///
    /// Basic usage:
    ///
    /// ```
    /// #![feature(string_replace_in_place)]
    ///
    /// let mut s = String::from("Test Results: 鉂屸潓鉂�");
    ///
    /// // Replace the rightmost 鉂� with a 鉁�
    /// s.replace_last('鉂�', "鉁�");
    /// assert_eq!(s, "Test Results: 鉂屸潓鉁�");
    /// ```
    #[cfg(not(no_global_oom_handling))]
    #[unstable(feature = "string_replace_in_place", issue = "147949")]
    pub fn replace_last<P: Pattern>(&mut self, from: P, to: &str)
    where
        for<'a> P::Searcher<'a>: core::str::pattern::ReverseSearcher<'a>,
    {
        let range = match self.rmatch_indices(from).next() {
            Some((start, match_str)) => start..start + match_str.len(),
            None => return,
        };

        self.replace_range(range, to);
    }

    /// Converts this `String` into a <code>[Box]<[str]></code>.
    ///
    /// Before doing the conversion, this method discards excess capacity like [`shrink_to_fit`].
    /// Note that this call may reallocate and copy the bytes of the string.
    ///
    /// [`shrink_to_fit`]: String::shrink_to_fit
    /// [str]: prim@str "str"
    ///
    /// # Examples
    ///
    /// ```
    /// let s = String::from("hello");
    ///
    /// let b = s.into_boxed_str();
    /// ```
    #[cfg(not(no_global_oom_handling))]
    #[stable(feature = "box_str", since = "1.4.0")]
    #[must_use = "`self` will be dropped if the result is not used"]
    #[inline]
    pub fn into_boxed_str(self) -> Box<str> {
        let slice = self.vec.into_boxed_slice();
        // ignore-tidy-undocumented-unsafe
        unsafe { from_boxed_utf8_unchecked(slice) }
    }

    /// Consumes and leaks the `String`, returning a mutable reference to the contents,
    /// `&'a mut str`.
    ///
    /// The caller has free choice over the returned lifetime, including `'static`. Indeed,
    /// this function is ideally used for data that lives for the remainder of the program's life,
    /// as dropping the returned reference will cause a memory leak.
    ///
    /// It does not reallocate or shrink the `String`, so the leaked allocation may include unused
    /// capacity that is not part of the returned slice. If you want to discard excess capacity,
    /// call [`into_boxed_str`], and then [`Box::leak`] instead. However, keep in mind that
    /// trimming the capacity may result in a reallocation and copy.
    ///
    /// [`into_boxed_str`]: Self::into_boxed_str
    ///
    /// # Examples
    ///
    /// ```
    /// let x = String::from("bucket");
    /// let static_ref: &'static mut str = x.leak();
    /// assert_eq!(static_ref, "bucket");
    /// # // FIXME(https://github.com/rust-lang/miri/issues/3670):
    /// # // use -Zmiri-disable-leak-check instead of unleaking in tests meant to leak.
    /// # drop(unsafe { Box::from_raw(static_ref) });
    /// ```
    #[stable(feature = "string_leak", since = "1.72.0")]
    #[inline]
    pub fn leak<'a>(self) -> &'a mut str {
        let slice = self.vec.leak();
        // ignore-tidy-undocumented-unsafe
        unsafe { from_utf8_unchecked_mut(slice) }
    }
}

impl FromUtf8Error {
    /// Returns a slice of [`u8`]s bytes that were attempted to convert to a `String`.
    ///
    /// # Examples
    ///
    /// ```
    /// // some invalid bytes, in a vector
    /// let bytes = vec![0, 159];
    ///
    /// let value = String::from_utf8(bytes);
    ///
    /// assert_eq!(&[0, 159], value.unwrap_err().as_bytes());
    /// ```
    #[must_use]
    #[stable(feature = "from_utf8_error_as_bytes", since = "1.26.0")]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..]
    }

    /// Converts the bytes into a `String` lossily, substituting invalid UTF-8
    /// sequences with replacement characters.
    ///
    /// See [`String::from_utf8_lossy`] for more details on replacement of
    /// invalid sequences, and [`String::from_utf8_lossy_owned`] for the
    /// `String` function which corresponds to this function.
    ///
    /// This is useful in conjunction with [`String::from_utf8`] when you need
    /// to branch on whether the bytes are valid UTF-8, but still want to
    /// recover a lossily converted `String` in the error case. Use
    /// [`String::from_utf8_lossy_owned`] if you always need a lossily converted
    /// `String`.
    ///
    /// Since the original [`String::from_utf8`] error records where validation
    /// stopped, this method does not need to re-check the already valid prefix
    /// of the byte sequence.
    ///
    /// # Examples
    ///
    /// ```
    /// // some invalid bytes
    /// let input: Vec<u8> = b"Hello \xF0\x90\x80World".into();
    ///
    /// let (output, had_invalid_utf8) = match String::from_utf8(input) {
    ///     Ok(output) => (output, false),
    ///     Err(error) => {
    ///         // The bytes were not valid UTF-8, but we can still recover a string.
    ///         (error.into_utf8_lossy(), true)
    ///     }
    /// };
    ///
    /// assert_eq!(String::from("Hello 锟絎orld"), output);
    /// assert!(had_invalid_utf8);
    /// ```
    #[must_use]
    #[cfg(not(no_global_oom_handling))]
    #[stable(feature = "string_from_utf8_lossy_owned", since = "1.99.0")]
    pub fn into_utf8_lossy(self) -> String {
        const REPLACEMENT: &str = "\u{FFFD}";

        let mut res = {
            let mut v = Vec::with_capacity(self.bytes.len());

            // `Utf8Error::valid_up_to` returns the maximum index of validated
            // UTF-8 bytes. Copy the valid bytes into the output buffer.
            v.extend_from_slice(&self.bytes[..self.error.valid_up_to()]);

            // SAFETY: This is safe because the only bytes present in the buffer
            // were validated as UTF-8 by the call to `String::from_utf8` which
            // produced this `FromUtf8Error`.
            unsafe { String::from_utf8_unchecked(v) }
        };

        let iter = self.bytes[self.error.valid_up_to()..].utf8_chunks();

        for chunk in iter {
            res.push_str(chunk.valid());
            if !chunk.invalid().is_empty() {
                res.push_str(REPLACEMENT);
            }
        }

        res
    }

    /// Returns the bytes that were attempted to convert to a `String`.
    ///
    /// This method is carefully constructed to avoid allocation. It will
    /// consume the error, moving out the bytes, so that a copy of the bytes
    /// does not need to be made.
    ///
    /// # Examples
    ///
    /// ```
    /// // some invalid bytes, in a vector
    /// let bytes = vec![0, 159];
    ///
    /// let value = String::from_utf8(bytes);
    ///
    /// assert_eq!(vec![0, 159], value.unwrap_err().into_bytes());
    /// ```
    #[must_use = "`self` will be dropped if the result is not used"]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    /// Fetch a `Utf8Error` to get more details about the conversion failure.
    ///
    /// The [`Utf8Error`] type provided by [`std::str`] represents an error that may
    /// occur when converting a slice of [`u8`]s to a [`&str`]. In this sense, it's
    /// an analogue to `FromUtf8Error`. See its documentation for more details
    /// on using it.
    ///
    /// [`std::str`]: core::str "std::str"
    /// [`&str`]: prim@str "&str"
    ///
    /// # Examples
    ///
    /// ```
    /// // some invalid bytes, in a vector
    /// let bytes = vec![0, 159];
    ///
    /// let error = String::from_utf8(bytes).unwrap_err().utf8_error();
    ///
    /// // the first byte is invalid here
    /// assert_eq!(1, error.valid_up_to());
    /// ```
    #[must_use]
    #[stable(feature = "rust1", since = "1.0.0")]
    pub fn utf8_error(&self) -> Utf8Error {
        self.error
    }
}

#[stable(feature = "rust1", since = "1.0.0")]
impl fmt::Display for FromUtf8Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.error, f)
    }
}

#[stable(feature = "rust1", since = "1.0.0")]
impl fmt::Display for FromUtf16Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            FromUtf16ErrorKind::LoneSurrogate => "invalid utf-16: lone surrogate found",
            FromUtf16ErrorKind::OddBytes => "invalid utf-16: odd number of bytes",
        }
        .fmt(f)
    }
}

#[stable(feature = "rust1", since = "1.0.0")]
impl Error for FromUtf8Error {}

#[stable(feature = "rust1", since = "1.0.0")]
impl Error for FromUtf16Error {}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "rust1", since = "1.0.0")]
impl Clone for String {
    fn clone(&self) -> Self {
        String { vec: self.vec.clone() }
    }

    /// Clones the contents of `source` into `self`.
    ///
    /// This method is preferred over simply assigning `source.clone()` to `self`,
    /// as it avoids reallocation if possible.
    fn clone_from(&mut self, source: &Self) {
        self.vec.clone_from(&source.vec);
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "rust1", since = "1.0.0")]
impl FromIterator<char> for String {
    fn from_iter<I: IntoIterator<Item = char>>(iter: I) -> String {
        let mut buf = String::new();
        buf.extend(iter);
        buf
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "string_from_iter_by_ref", since = "1.17.0")]
impl<'a> FromIterator<&'a char> for String {
    fn from_iter<I: IntoIterator<Item = &'a char>>(iter: I) -> String {
        let mut buf = String::new();
        buf.extend(iter);
        buf
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "rust1", since = "1.0.0")]
impl<'a> FromIterator<&'a str> for String {
    fn from_iter<I: IntoIterator<Item = &'a str>>(iter: I) -> String {
        let mut buf = String::new();
        buf.extend(iter);
        buf
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "extend_string", since = "1.4.0")]
impl FromIterator<String> for String {
    fn from_iter<I: IntoIterator<Item = String>>(iter: I) -> String {
        let mut iterator = iter.into_iter();

        // Because we're iterating over `String`s, we can avoid at least
        // one allocation by getting the first string from the iterator
        // and appending to it all the subsequent strings.
        match iterator.next() {
            None => String::new(),
            Some(mut buf) => {
                buf.extend(iterator);
                buf
            }
        }
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "box_str2", since = "1.45.0")]
impl<A: Allocator> FromIterator<Box<str, A>> for String {
    fn from_iter<I: IntoIterator<Item = Box<str, A>>>(iter: I) -> String {
        let mut buf = String::new();
        buf.extend(iter);
        buf
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "herd_cows", since = "1.19.0")]
impl<'a> FromIterator<Cow<'a, str>> for String {
    fn from_iter<I: IntoIterator<Item = Cow<'a, str>>>(iter: I) -> String {
        let mut iterator = iter.into_iter();

        // Because we're iterating over CoWs, we can (potentially) avoid at least
        // one allocation by getting the first item and appending to it all the
        // subsequent items.
        match iterator.next() {
            None => String::new(),
            Some(cow) => {
                let mut buf = cow.into_owned();
                buf.extend(iterator);
                buf
            }
        }
    }
}

#[cfg(not(no_global_oom_handling))]
#[unstable(feature = "ascii_char", issue = "110998")]
impl FromIterator<core::ascii::Char> for String {
    fn from_iter<I: IntoIterator<Item = core::ascii::Char>>(iter: I) -> Self {
        let buf = iter.into_iter().map(core::ascii::Char::to_u8).collect();
        // SAFETY: `buf` is guaranteed to be valid UTF-8 because the `core::ascii::Char` type
        // only contains ASCII values (0x00-0x7F), which are valid UTF-8.
        unsafe { String::from_utf8_unchecked(buf) }
    }
}

#[cfg(not(no_global_oom_handling))]
#[unstable(feature = "ascii_char", issue = "110998")]
impl<'a> FromIterator<&'a core::ascii::Char> for String {
    fn from_iter<I: IntoIterator<Item = &'a core::ascii::Char>>(iter: I) -> Self {
        let buf = iter.into_iter().copied().map(core::ascii::Char::to_u8).collect();
        // SAFETY: `buf` is guaranteed to be valid UTF-8 because the `core::ascii::Char` type
        // only contains ASCII values (0x00-0x7F), which are valid UTF-8.
        unsafe { String::from_utf8_unchecked(buf) }
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "rust1", since = "1.0.0")]
impl Extend<char> for String {
    fn extend<I: IntoIterator<Item = char>>(&mut self, iter: I) {
        let iterator = iter.into_iter();
        let (lower_bound, _) = iterator.size_hint();
        self.reserve(lower_bound);
        iterator.for_each(move |c| self.push(c));
    }

    #[inline]
    fn extend_one(&mut self, c: char) {
        self.push(c);
    }

    #[inline]
    fn extend_reserve(&mut self, additional: usize) {
        self.reserve(additional);
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "extend_ref", since = "1.2.0")]
impl<'a> Extend<&'a char> for String {
    fn extend<I: IntoIterator<Item = &'a char>>(&mut self, iter: I) {
        self.extend(iter.into_iter().cloned());
    }

    #[inline]
    fn extend_one(&mut self, &c: &'a char) {
        self.push(c);
    }

    #[inline]
    fn extend_reserve(&mut self, additional: usize) {
        self.reserve(additional);
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "rust1", since = "1.0.0")]
impl<'a> Extend<&'a str> for String {
    fn extend<I: IntoIterator<Item = &'a str>>(&mut self, iter: I) {
        <I as SpecExtendStr>::spec_extend_into(iter, self)
    }

    #[inline]
    fn extend_one(&mut self, s: &'a str) {
        self.push_str(s);
    }
}

#[cfg(not(no_global_oom_handling))]
trait SpecExtendStr {
    fn spec_extend_into(self, s: &mut String);
}

#[cfg(not(no_global_oom_handling))]
impl<'a, T: IntoIterator<Item = &'a str>> SpecExtendStr for T {
    default fn spec_extend_into(self, target: &mut String) {
        self.into_iter().for_each(move |s| target.push_str(s));
    }
}

#[cfg(not(no_global_oom_handling))]
impl SpecExtendStr for [&str] {
    fn spec_extend_into(self, target: &mut String) {
        target.push_str_slice(&self);
    }
}

#[cfg(not(no_global_oom_handling))]
impl<const N: usize> SpecExtendStr for [&str; N] {
    fn spec_extend_into(self, target: &mut String) {
        target.push_str_slice(&self[..]);
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "box_str2", since = "1.45.0")]
impl<A: Allocator> Extend<Box<str, A>> for String {
    fn extend<I: IntoIterator<Item = Box<str, A>>>(&mut self, iter: I) {
        iter.into_iter().for_each(move |s| self.push_str(&s));
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "extend_string", since = "1.4.0")]
impl Extend<String> for String {
    fn extend<I: IntoIterator<Item = String>>(&mut self, iter: I) {
        iter.into_iter().for_each(move |s| self.push_str(&s));
    }

    #[inline]
    fn extend_one(&mut self, s: String) {
        self.push_str(&s);
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "herd_cows", since = "1.19.0")]
impl<'a> Extend<Cow<'a, str>> for String {
    fn extend<I: IntoIterator<Item = Cow<'a, str>>>(&mut self, iter: I) {
        iter.into_iter().for_each(move |s| self.push_str(&s));
    }

    #[inline]
    fn extend_one(&mut self, s: Cow<'a, str>) {
        self.push_str(&s);
    }
}

#[cfg(not(no_global_oom_handling))]
#[unstable(feature = "ascii_char", issue = "110998")]
impl Extend<core::ascii::Char> for String {
    #[inline]
    fn extend<I: IntoIterator<Item = core::ascii::Char>>(&mut self, iter: I) {
        self.vec.extend(iter.into_iter().map(|c| c.to_u8()));
    }

    #[inline]
    fn extend_one(&mut self, c: core::ascii::Char) {
        self.vec.push(c.to_u8());
    }
}

#[cfg(not(no_global_oom_handling))]
#[unstable(feature = "ascii_char", issue = "110998")]
impl<'a> Extend<&'a core::ascii::Char> for String {
    #[inline]
    fn extend<I: IntoIterator<Item = &'a core::ascii::Char>>(&mut self, iter: I) {
        self.extend(iter.into_iter().cloned());
    }

    #[inline]
    fn extend_one(&mut self, c: &'a core::ascii::Char) {
        self.vec.push(c.to_u8());
    }
}

/// A convenience impl that delegates to the impl for `&str`.
///
/// # Examples
///
/// ```
/// assert_eq!(String::from("Hello world").find("world"), Some(6));
/// ```
#[unstable(
    feature = "pattern",
    reason = "API not fully fleshed out and ready to be stabilized",
    issue = "27721"
)]
impl<'b> Pattern for &'b String {
    type Searcher<'a> = <&'b str as Pattern>::Searcher<'a>;

    fn into_searcher(self, haystack: &str) -> <&'b str as Pattern>::Searcher<'_> {
        self[..].into_searcher(haystack)
    }

    #[inline]
    fn is_contained_in(self, haystack: &str) -> bool {
        self[..].is_contained_in(haystack)
    }

    #[inline]
    fn is_prefix_of(self, haystack: &str) -> bool {
        self[..].is_prefix_of(haystack)
    }

    #[inline]
    fn strip_prefix_of(self, haystack: &str) -> Option<&str> {
        self[..].strip_prefix_of(haystack)
    }

    #[inline]
    fn is_suffix_of<'a>(self, haystack: &'a str) -> bool
    where
        Self::Searcher<'a>: core::str::pattern::ReverseSearcher<'a>,
    {
        self[..].is_suffix_of(haystack)
    }

    #[inline]
    fn strip_suffix_of<'a>(self, haystack: &'a str) -> Option<&'a str>
    where
        Self::Searcher<'a>: core::str::pattern::ReverseSearcher<'a>,
    {
        self[..].strip_suffix_of(haystack)
    }

    #[inline]
    fn as_utf8_pattern(&self) -> Option<Utf8Pattern<'_>> {
        Some(Utf8Pattern::StringPattern(self.as_str()))
    }
}

macro_rules! impl_eq {
    ($lhs:ty, $rhs: ty) => {
        #[stable(feature = "rust1", since = "1.0.0")]
        impl PartialEq<$rhs> for $lhs {
            #[inline]
            fn eq(&self, other: &$rhs) -> bool {
                PartialEq::eq(&self[..], &other[..])
            }
            #[inline]
            fn ne(&self, other: &$rhs) -> bool {
                PartialEq::ne(&self[..], &other[..])
            }
        }

        #[stable(feature = "rust1", since = "1.0.0")]
        impl PartialEq<$lhs> for $rhs {
            #[inline]
            fn eq(&self, other: &$lhs) -> bool {
                PartialEq::eq(&self[..], &other[..])
            }
            #[inline]
            fn ne(&self, other: &$lhs) -> bool {
                PartialEq::ne(&self[..], &other[..])
            }
        }
    };
}

impl_eq! { String, str }
impl_eq! { String, &str }
#[cfg(not(no_global_oom_handling))]
impl_eq! { Cow<'_, str>, str }
#[cfg(not(no_global_oom_handling))]
impl_eq! { Cow<'_, str>, &'_ str }
#[cfg(not(no_global_oom_handling))]
impl_eq! { Cow<'_, str>, String }

#[stable(feature = "rust1", since = "1.0.0")]
#[rustc_const_unstable(feature = "const_default", issue = "143894")]
const impl Default for String {
    /// Creates an empty `String`.
    #[inline]
    fn default() -> String {
        String::new()
    }
}

#[stable(feature = "rust1", since = "1.0.0")]
impl fmt::Display for String {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&**self, f)
    }
}

#[stable(feature = "rust1", since = "1.0.0")]
impl fmt::Debug for String {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&**self, f)
    }
}

#[stable(feature = "rust1", since = "1.0.0")]
impl hash::Hash for String {
    #[inline]
    fn hash<H: hash::Hasher>(&self, hasher: &mut H) {
        (**self).hash(hasher)
    }
}

/// Implements the `+` operator for concatenating two strings.
///
/// This consumes the `String` on the left-hand side and re-uses its buffer (growing it if
/// necessary). This is done to avoid allocating a new `String` and copying the entire contents on
/// every operation, which would lead to *O*(*n*^2) running time when building an *n*-byte string by
/// repeated concatenation.
///
/// The string on the right-hand side is only borrowed; its contents are copied into the returned
/// `String`.
///
/// # Examples
///
/// Concatenating two `String`s takes the first by value and borrows the second:
///
/// ```
/// let a = String::from("hello");
/// let b = String::from(" world");
/// let c = a + &b;
/// // `a` is moved and can no longer be used here.
/// ```
///
/// If you want to keep using the first `String`, you can clone it and append to the clone instead:
///
/// ```
/// let a = String::from("hello");
/// let b = String::from(" world");
/// let c = a.clone() + &b;
/// // `a` is still valid here.
/// ```
///
/// Concatenating `&str` slices can be done by converting the first to a `String`:
///
/// ```
/// let a = "hello";
/// let b = " world";
/// let c = a.to_string() + b;
/// ```
#[cfg(not(no_global_oom_handling))]
#[stable(feature = "rust1", since = "1.0.0")]
impl Add<&str> for String {
    type Output = String;

    #[inline]
    fn add(mut self, other: &str) -> String {
        self.push_str(other);
        self
    }
}

/// Implements the `+=` operator for appending to a `String`.
///
/// This has the same behavior as the [`push_str`][String::push_str] method.
#[cfg(not(no_global_oom_handling))]
#[stable(feature = "stringaddassign", since = "1.12.0")]
impl AddAssign<&str> for String {
    #[inline]
    fn add_assign(&mut self, other: &str) {
        self.push_str(other);
    }
}

#[stable(feature = "rust1", since = "1.0.0")]
impl<I> ops::Index<I> for String
where
    I: slice::SliceIndex<str>,
{
    type Output = I::Output;

    #[inline]
    fn index(&self, index: I) -> &I::Output {
        index.index(self.as_str())
    }
}

#[stable(feature = "rust1", since = "1.0.0")]
impl<I> ops::IndexMut<I> for String
where
    I: slice::SliceIndex<str>,
{
    #[inline]
    fn index_mut(&mut self, index: I) -> &mut I::Output {
        index.index_mut(self.as_mut_str())
    }
}

#[stable(feature = "rust1", since = "1.0.0")]
impl ops::Deref for String {
    type Target = str;

    #[inline]
    fn deref(&self) -> &str {
        self.as_str()
    }
}

#[unstable(feature = "deref_pure_trait", issue = "87121")]
unsafe impl ops::DerefPure for String {}

#[stable(feature = "derefmut_for_string", since = "1.3.0")]
impl ops::DerefMut for String {
    #[inline]
    fn deref_mut(&mut self) -> &mut str {
        self.as_mut_str()
    }
}

/// A type alias for [`!`].
///
/// This alias exists for backwards compatibility, and may be eventually deprecated.
#[stable(feature = "str_parse_error", since = "1.5.0")]
pub type ParseError = !;

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "rust1", since = "1.0.0")]
impl FromStr for String {
    type Err = !;
    #[inline]
    fn from_str(s: &str) -> Result<String, !> {
        Ok(String::from(s))
    }
}

/// A trait for converting a value to a `String`.
///
/// This trait is automatically implemented for any type which implements the
/// [`Display`] trait. As such, `ToString` shouldn't be implemented directly:
/// [`Display`] should be implemented instead, and you get the `ToString`
/// implementation for free.
///
/// [`Display`]: fmt::Display
#[rustc_diagnostic_item = "ToString"]
#[stable(feature = "rust1", since = "1.0.0")]
pub trait ToString {
    /// Converts the given value to a `String`.
    ///
    /// # Examples
    ///
    /// ```
    /// let i = 5;
    /// let five = String::from("5");
    ///
    /// assert_eq!(five, i.to_string());
    /// ```
    #[rustc_conversion_suggestion]
    #[stable(feature = "rust1", since = "1.0.0")]
    #[rustc_diagnostic_item = "to_string_method"]
    fn to_string(&self) -> String;
}

/// # Panics
///
/// In this implementation, the `to_string` method panics
/// if the `Display` implementation returns an error.
/// This indicates an incorrect `Display` implementation
/// since `fmt::Write for String` never returns an error itself.
#[cfg(not(no_global_oom_handling))]
#[stable(feature = "rust1", since = "1.0.0")]
impl<T: fmt::Display + ?Sized> ToString for T {
    #[inline]
    fn to_string(&self) -> String {
        <Self as SpecToString>::spec_to_string(self)
    }
}

#[cfg(not(no_global_oom_handling))]
trait SpecToString {
    fn spec_to_string(&self) -> String;
}

#[cfg(not(no_global_oom_handling))]
impl<T: fmt::Display + ?Sized> SpecToString for T {
    // A common guideline is to not inline generic functions. However,
    // removing `#[inline]` from this method causes non-negligible regressions.
    // See <https://github.com/rust-lang/rust/pull/74852>, the last attempt
    // to try to remove it.
    #[inline]
    default fn spec_to_string(&self) -> String {
        let mut buf = String::new();
        let mut formatter =
            core::fmt::Formatter::new(&mut buf, core::fmt::FormattingOptions::new());
        // Bypass format_args!() to avoid write_str with zero-length strs
        fmt::Display::fmt(self, &mut formatter)
            .expect("a Display implementation returned an error unexpectedly");
        buf
    }
}

#[cfg(not(no_global_oom_handling))]
impl SpecToString for core::ascii::Char {
    #[inline]
    fn spec_to_string(&self) -> String {
        self.as_str().to_owned()
    }
}

#[cfg(not(no_global_oom_handling))]
impl SpecToString for char {
    #[inline]
    fn spec_to_string(&self) -> String {
        String::from(self.encode_utf8(&mut [0; char::MAX_LEN_UTF8]))
    }
}

#[cfg(not(no_global_oom_handling))]
impl SpecToString for bool {
    #[inline]
    fn spec_to_string(&self) -> String {
        String::from(if *self { "true" } else { "false" })
    }
}

macro_rules! impl_to_string {
    ($($signed:ident, $unsigned:ident,)*) => {
        $(
        #[cfg(not(no_global_oom_handling))]
        #[cfg(not(feature = "optimize_for_size"))]
        impl SpecToString for $signed {
            #[inline]
            fn spec_to_string(&self) -> String {
                const SIZE: usize = $signed::MAX.ilog10() as usize + 1;
                let mut buf = [core::mem::MaybeUninit::<u8>::uninit(); SIZE];
                // Only difference between signed and unsigned are these 8 lines.
                let mut out;
                if *self < 0 {
                    out = String::with_capacity(SIZE + 1);
                    out.push('-');
                } else {
                    out = String::with_capacity(SIZE);
                }

                // SAFETY: `buf` is always big enough to contain all the digits.
                unsafe { out.push_str(self.unsigned_abs()._fmt(&mut buf)); }
                out
            }
        }
        #[cfg(not(no_global_oom_handling))]
        #[cfg(not(feature = "optimize_for_size"))]
        impl SpecToString for $unsigned {
            #[inline]
            fn spec_to_string(&self) -> String {
                const SIZE: usize = $unsigned::MAX.ilog10() as usize + 1;
                let mut buf = [core::mem::MaybeUninit::<u8>::uninit(); SIZE];

                // SAFETY: `buf` is always big enough to contain all the digits.
                unsafe { self._fmt(&mut buf).to_string() }
            }
        }
        )*
    }
}

impl_to_string! {
    i8, u8,
    i16, u16,
    i32, u32,
    i64, u64,
    isize, usize,
    i128, u128,
}

#[cfg(not(no_global_oom_handling))]
#[cfg(feature = "optimize_for_size")]
impl SpecToString for u8 {
    #[inline]
    fn spec_to_string(&self) -> String {
        let mut buf = String::with_capacity(3);
        let mut n = *self;
        if n >= 10 {
            if n >= 100 {
                buf.push((b'0' + n / 100) as char);
                n %= 100;
            }
            buf.push((b'0' + n / 10) as char);
            n %= 10;
        }
        buf.push((b'0' + n) as char);
        buf
    }
}

#[cfg(not(no_global_oom_handling))]
#[cfg(feature = "optimize_for_size")]
impl SpecToString for i8 {
    #[inline]
    fn spec_to_string(&self) -> String {
        let mut buf = String::with_capacity(4);
        if self.is_negative() {
            buf.push('-');
        }
        let mut n = self.unsigned_abs();
        if n >= 10 {
            if n >= 100 {
                buf.push('1');
                n -= 100;
            }
            buf.push((b'0' + n / 10) as char);
            n %= 10;
        }
        buf.push((b'0' + n) as char);
        buf
    }
}

#[cfg(not(no_global_oom_handling))]
macro_rules! to_string_str {
    {$($type:ty,)*} => {
        $(
            impl SpecToString for $type {
                #[inline]
                fn spec_to_string(&self) -> String {
                    let s: &str = self;
                    String::from(s)
                }
            }
        )*
    };
}

#[cfg(not(no_global_oom_handling))]
to_string_str! {
    Cow<'_, str>,
    String,
    // Generic/generated code can sometimes have multiple, nested references
    // for strings, including `&&&str`s that would never be written
    // by hand.
    &&&&&&&&&&&&str,
    &&&&&&&&&&&str,
    &&&&&&&&&&str,
    &&&&&&&&&str,
    &&&&&&&&str,
    &&&&&&&str,
    &&&&&&str,
    &&&&&str,
    &&&&str,
    &&&str,
    &&str,
    &str,
    str,
}

#[cfg(not(no_global_oom_handling))]
impl SpecToString for fmt::Arguments<'_> {
    #[inline]
    fn spec_to_string(&self) -> String {
        crate::fmt::format(*self)
    }
}

#[stable(feature = "rust1", since = "1.0.0")]
impl AsRef<str> for String {
    #[inline]
    fn as_ref(&self) -> &str {
        self
    }
}

#[stable(feature = "string_as_mut", since = "1.43.0")]
impl AsMut<str> for String {
    #[inline]
    fn as_mut(&mut self) -> &mut str {
        self
    }
}

#[stable(feature = "rust1", since = "1.0.0")]
impl AsRef<[u8]> for String {
    #[inline]
    fn as_ref(&self) -> &[u8] {
        self.as_bytes()
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "rust1", since = "1.0.0")]
impl From<&str> for String {
    /// Converts a `&str` into a [`String`].
    ///
    /// The result is allocated on the heap.
    #[inline]
    fn from(s: &str) -> String {
        s.to_owned()
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "from_mut_str_for_string", since = "1.44.0")]
impl From<&mut str> for String {
    /// Converts a `&mut str` into a [`String`].
    ///
    /// The result is allocated on the heap.
    #[inline]
    fn from(s: &mut str) -> String {
        s.to_owned()
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "from_ref_string", since = "1.35.0")]
impl From<&String> for String {
    /// Converts a `&String` into a [`String`].
    ///
    /// This clones `s` and returns the clone.
    #[inline]
    fn from(s: &String) -> String {
        s.clone()
    }
}

// note: test pulls in std, which causes errors here
#[stable(feature = "string_from_box", since = "1.18.0")]
impl From<Box<str>> for String {
    /// Converts the given boxed `str` slice to a [`String`].
    /// It is notable that the `str` slice is owned.
    ///
    /// # Examples
    ///
    /// ```
    /// let s1: String = String::from("hello world");
    /// let s2: Box<str> = s1.into_boxed_str();
    /// let s3: String = String::from(s2);
    ///
    /// assert_eq!("hello world", s3)
    /// ```
    fn from(s: Box<str>) -> String {
        s.into_string()
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "box_from_str", since = "1.20.0")]
impl From<String> for Box<str> {
    /// Converts the given [`String`] to a boxed `str` slice that is owned.
    ///
    /// # Examples
    ///
    /// ```
    /// let s1: String = String::from("hello world");
    /// let s2: Box<str> = Box::from(s1);
    /// let s3: String = String::from(s2);
    ///
    /// assert_eq!("hello world", s3)
    /// ```
    fn from(s: String) -> Box<str> {
        s.into_boxed_str()
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "string_from_cow_str", since = "1.14.0")]
impl<'a> From<Cow<'a, str>> for String {
    /// Converts a clone-on-write string to an owned
    /// instance of [`String`].
    ///
    /// This extracts the owned string,
    /// clones the string if it is not already owned.
    ///
    /// # Example
    ///
    /// ```
    /// # use std::borrow::Cow;
    /// // If the string is not owned...
    /// let cow: Cow<'_, str> = Cow::Borrowed("eggplant");
    /// // It will allocate on the heap and copy the string.
    /// let owned: String = String::from(cow);
    /// assert_eq!(&owned[..], "eggplant");
    /// ```
    fn from(s: Cow<'a, str>) -> String {
        s.into_owned()
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "rust1", since = "1.0.0")]
impl<'a> From<&'a str> for Cow<'a, str> {
    /// Converts a string slice into a [`Borrowed`] variant.
    /// No heap allocation is performed, and the string
    /// is not copied.
    ///
    /// # Example
    ///
    /// ```
    /// # use std::borrow::Cow;
    /// assert_eq!(Cow::from("eggplant"), Cow::Borrowed("eggplant"));
    /// ```
    ///
    /// [`Borrowed`]: crate::borrow::Cow::Borrowed "borrow::Cow::Borrowed"
    #[inline]
    fn from(s: &'a str) -> Cow<'a, str> {
        Cow::Borrowed(s)
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "rust1", since = "1.0.0")]
impl<'a> From<String> for Cow<'a, str> {
    /// Converts a [`String`] into an [`Owned`] variant.
    /// No heap allocation is performed, and the string
    /// is not copied.
    ///
    /// # Example
    ///
    /// ```
    /// # use std::borrow::Cow;
    /// let s = "eggplant".to_string();
    /// let s2 = "eggplant".to_string();
    /// assert_eq!(Cow::from(s), Cow::<'static, str>::Owned(s2));
    /// ```
    ///
    /// [`Owned`]: crate::borrow::Cow::Owned "borrow::Cow::Owned"
    #[inline]
    fn from(s: String) -> Cow<'a, str> {
        Cow::Owned(s)
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "cow_from_string_ref", since = "1.28.0")]
impl<'a> From<&'a String> for Cow<'a, str> {
    /// Converts a [`String`] reference into a [`Borrowed`] variant.
    /// No heap allocation is performed, and the string
    /// is not copied.
    ///
    /// # Example
    ///
    /// ```
    /// # use std::borrow::Cow;
    /// let s = "eggplant".to_string();
    /// assert_eq!(Cow::from(&s), Cow::Borrowed("eggplant"));
    /// ```
    ///
    /// [`Borrowed`]: crate::borrow::Cow::Borrowed "borrow::Cow::Borrowed"
    #[inline]
    fn from(s: &'a String) -> Cow<'a, str> {
        Cow::Borrowed(s.as_str())
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "cow_str_from_iter", since = "1.12.0")]
impl<'a> FromIterator<char> for Cow<'a, str> {
    fn from_iter<I: IntoIterator<Item = char>>(it: I) -> Cow<'a, str> {
        Cow::Owned(FromIterator::from_iter(it))
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "cow_str_from_iter", since = "1.12.0")]
impl<'a, 'b> FromIterator<&'b str> for Cow<'a, str> {
    fn from_iter<I: IntoIterator<Item = &'b str>>(it: I) -> Cow<'a, str> {
        Cow::Owned(FromIterator::from_iter(it))
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "cow_str_from_iter", since = "1.12.0")]
impl<'a> FromIterator<String> for Cow<'a, str> {
    fn from_iter<I: IntoIterator<Item = String>>(it: I) -> Cow<'a, str> {
        Cow::Owned(FromIterator::from_iter(it))
    }
}

#[cfg(not(no_global_oom_handling))]
#[unstable(feature = "ascii_char", issue = "110998")]
impl<'a> FromIterator<core::ascii::Char> for Cow<'a, str> {
    fn from_iter<I: IntoIterator<Item = core::ascii::Char>>(it: I) -> Self {
        Cow::Owned(FromIterator::from_iter(it))
    }
}

#[stable(feature = "from_string_for_vec_u8", since = "1.14.0")]
impl From<String> for Vec<u8> {
    /// Converts the given [`String`] to a vector [`Vec`] that holds values of type [`u8`].
    ///
    /// # Examples
    ///
    /// ```
    /// let s1 = String::from("hello world");
    /// let v1 = Vec::from(s1);
    ///
    /// for b in v1 {
    ///     println!("{b}");
    /// }
    /// ```
    fn from(string: String) -> Vec<u8> {
        string.into_bytes()
    }
}

#[stable(feature = "try_from_vec_u8_for_string", since = "1.87.0")]
impl TryFrom<Vec<u8>> for String {
    type Error = FromUtf8Error;
    /// Converts the given [`Vec<u8>`] into a  [`String`] if it contains valid UTF-8 data.
    ///
    /// # Examples
    ///
    /// ```
    /// let s1 = b"hello world".to_vec();
    /// let v1 = String::try_from(s1).unwrap();
    /// assert_eq!(v1, "hello world");
    ///
    /// ```
    fn try_from(bytes: Vec<u8>) -> Result<Self, Self::Error> {
        Self::from_utf8(bytes)
    }
}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "rust1", since = "1.0.0")]
impl fmt::Write for String {
    #[inline]
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.push_str(s);
        Ok(())
    }

    #[inline]
    fn write_char(&mut self, c: char) -> fmt::Result {
        self.push(c);
        Ok(())
    }
}

/// An iterator over the [`char`]s of a string.
///
/// This struct is created by the [`into_chars`] method on [`String`].
/// See its documentation for more.
///
/// [`char`]: prim@char
/// [`into_chars`]: String::into_chars
#[cfg_attr(not(no_global_oom_handling), derive(Clone))]
#[must_use = "iterators are lazy and do nothing unless consumed"]
#[unstable(feature = "string_into_chars", issue = "133125")]
pub struct IntoChars {
    bytes: vec::IntoIter<u8>,
}

#[unstable(feature = "string_into_chars", issue = "133125")]
impl fmt::Debug for IntoChars {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("IntoChars").field(&self.as_str()).finish()
    }
}

impl IntoChars {
    /// Views the underlying data as a subslice of the original data.
    ///
    /// # Examples
    ///
    /// ```
    /// #![feature(string_into_chars)]
    ///
    /// let mut chars = String::from("abc").into_chars();
    ///
    /// assert_eq!(chars.as_str(), "abc");
    /// chars.next();
    /// assert_eq!(chars.as_str(), "bc");
    /// chars.next();
    /// chars.next();
    /// assert_eq!(chars.as_str(), "");
    /// ```
    #[unstable(feature = "string_into_chars", issue = "133125")]
    #[must_use]
    #[inline]
    pub fn as_str(&self) -> &str {
        // SAFETY: `bytes` is a valid UTF-8 string.
        unsafe { str::from_utf8_unchecked(self.bytes.as_slice()) }
    }

    /// Consumes the `IntoChars`, returning the remaining string.
    ///
    /// # Examples
    ///
    /// ```
    /// #![feature(string_into_chars)]
    ///
    /// let chars = String::from("abc").into_chars();
    /// assert_eq!(chars.into_string(), "abc");
    ///
    /// let mut chars = String::from("def").into_chars();
    /// chars.next();
    /// assert_eq!(chars.into_string(), "ef");
    /// ```
    #[cfg(not(no_global_oom_handling))]
    #[unstable(feature = "string_into_chars", issue = "133125")]
    #[inline]
    pub fn into_string(self) -> String {
        // SAFETY: `bytes` are kept in UTF-8 form, only removing whole `char`s at a time.
        unsafe { String::from_utf8_unchecked(self.bytes.collect()) }
    }

    #[inline]
    fn iter(&self) -> CharIndices<'_> {
        self.as_str().char_indices()
    }
}

#[unstable(feature = "string_into_chars", issue = "133125")]
impl Iterator for IntoChars {
    type Item = char;

    #[inline]
    fn next(&mut self) -> Option<char> {
        let mut iter = self.iter();
        match iter.next() {
            None => None,
            Some((_, ch)) => {
                let offset = iter.offset();
                // `offset` is a valid index.
                let _ = self.bytes.advance_by(offset);
                Some(ch)
            }
        }
    }

    #[inline]
    fn count(self) -> usize {
        self.iter().count()
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.iter().size_hint()
    }

    #[inline]
    fn last(mut self) -> Option<char> {
        self.next_back()
    }
}

#[unstable(feature = "string_into_chars", issue = "133125")]
impl DoubleEndedIterator for IntoChars {
    #[inline]
    fn next_back(&mut self) -> Option<char> {
        let len = self.as_str().len();
        let mut iter = self.iter();
        match iter.next_back() {
            None => None,
            Some((idx, ch)) => {
                // `idx` is a valid index.
                let _ = self.bytes.advance_back_by(len - idx);
                Some(ch)
            }
        }
    }
}

#[unstable(feature = "string_into_chars", issue = "133125")]
impl FusedIterator for IntoChars {}

/// A draining iterator for `String`.
///
/// This struct is created by the [`drain`] method on [`String`]. See its
/// documentation for more.
///
/// [`drain`]: String::drain
#[stable(feature = "drain", since = "1.6.0")]
pub struct Drain<'a> {
    /// Will be used as &'a mut String in the destructor
    string: *mut String,
    /// Start of part to remove
    start: usize,
    /// End of part to remove
    end: usize,
    /// Current remaining range to remove
    iter: Chars<'a>,
}

#[stable(feature = "collection_debug", since = "1.17.0")]
impl fmt::Debug for Drain<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Drain").field(&self.as_str()).finish()
    }
}

#[stable(feature = "drain", since = "1.6.0")]
unsafe impl Sync for Drain<'_> {}
#[stable(feature = "drain", since = "1.6.0")]
unsafe impl Send for Drain<'_> {}

#[stable(feature = "drain", since = "1.6.0")]
impl Drop for Drain<'_> {
    fn drop(&mut self) {
        // ignore-tidy-undocumented-unsafe
        unsafe {
            // Use Vec::drain. "Reaffirm" the bounds checks to avoid
            // panic code being inserted again.
            let self_vec = (*self.string).as_mut_vec();
            if self.start <= self.end && self.end <= self_vec.len() {
                self_vec.drain(self.start..self.end);
            }
        }
    }
}

impl<'a> Drain<'a> {
    /// Returns the remaining (sub)string of this iterator as a slice.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut s = String::from("abc");
    /// let mut drain = s.drain(..);
    /// assert_eq!(drain.as_str(), "abc");
    /// let _ = drain.next().unwrap();
    /// assert_eq!(drain.as_str(), "bc");
    /// ```
    #[must_use]
    #[stable(feature = "string_drain_as_str", since = "1.55.0")]
    pub fn as_str(&self) -> &str {
        self.iter.as_str()
    }
}

#[stable(feature = "string_drain_as_str", since = "1.55.0")]
impl<'a> AsRef<str> for Drain<'a> {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

#[stable(feature = "string_drain_as_str", since = "1.55.0")]
impl<'a> AsRef<[u8]> for Drain<'a> {
    fn as_ref(&self) -> &[u8] {
        self.as_str().as_bytes()
    }
}

#[stable(feature = "drain", since = "1.6.0")]
impl Iterator for Drain<'_> {
    type Item = char;

    #[inline]
    fn next(&mut self) -> Option<char> {
        self.iter.next()
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.iter.size_hint()
    }

    #[inline]
    fn last(mut self) -> Option<char> {
        self.next_back()
    }
}

#[stable(feature = "drain", since = "1.6.0")]
impl DoubleEndedIterator for Drain<'_> {
    #[inline]
    fn next_back(&mut self) -> Option<char> {
        self.iter.next_back()
    }
}

#[stable(feature = "fused", since = "1.26.0")]
impl FusedIterator for Drain<'_> {}

#[cfg(not(no_global_oom_handling))]
#[stable(feature = "from_char_for_string", since = "1.46.0")]
impl From<char> for String {
    /// Allocates an owned [`String`] from a single character.
    ///
    /// # Example
    /// ```rust
    /// let c: char = 'a';
    /// let s: String = String::from(c);
    /// assert_eq!("a", &s[..]);
    /// ```
    #[inline]
    fn from(c: char) -> Self {
        c.to_string()
    }
}
                },
                "X" => x = int_arg(&r.value),
                "Y" => y = int_arg(&r.value),
                "SX" => sx = int_arg(&r.value),
                "SY" => sy = int_arg(&r.value),
                "Z" => z = int_arg(&r.value),

                "CAPTION" => match &r.value {
                    Value::Str(b) => {
                        caption = Some(if b.is_empty() {
                            b" ".to_vec()
                        } else {
                            b.clone()
                        });
                    }
                    _ => self.arg_type("WINDOW", name, "string", &r.value),
                },
                "FULLSCREEN" => fullscreen = int_arg(&r.value),
                "FULLSCREENBUTTON" => fullscreen_button = int_arg(&r.value),

                "MINIMIZE" => minimized = int_arg(&r.value),

                "CLOSEMODE" => close_mode = int_arg(&r.value),

                "ACTIVE" => {}

                "MAXMODE" => max_mode = int_arg(&r.value),
                "MINMODE" => min_mode = int_arg(&r.value),

                "WSX" => wsx = int_arg(&r.value),
                "WSY" => wsy = int_arg(&r.value),
                "FLASH" | "FLASHTIME" | "MENUID" | "REGIONID" | "DRAGID" | "RESIZE"
                | "MAXIMIZE" => {}
                other => unknown.push(other.to_string()),
            }
        }
        let no = no.unwrap_or(0);
        if !(0..=3).contains(&no) {
            self.push_diag(
                "WINDOW",
                error::recoverable(
                    error::code::WINDOW_UNSUPPORTED,
                    format!("WINDOW[NO={no}] outside the manual's 0..3"),
                ),
            );
            return;
        }
        if !unknown.is_empty() {
            let detail = format!("unclassified window argument: {}", unknown.join(","));
            self.push_diag(
                "WINDOW",
                error::unimplemented(error::code::WINDOW_UNSUPPORTED, detail),
            );
        }
        let mut pending: Option<Diag> = None;
        let alpha = match a {
            Some(v) => match i16::try_from(v) {
                Ok(v) => Some(v),
                Err(_) => {
                    pending = Some(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("WINDOW[A={v}] exceeds the s16 storage range"),
                    ));
                    None
                }
            },
            None => None,
        };
        let sx_u32 = match sx {
            Some(w) => match u32::try_from(w) {
                Ok(w) => Some(w),
                Err(_) => {
                    pending = Some(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("WINDOW[SX={w}] exceeds u32"),
                    ));
                    None
                }
            },
            None => None,
        };
        let sy_u32 = match sy {
            Some(h) => match u32::try_from(h) {
                Ok(h) => Some(h),
                Err(_) => {
                    pending = Some(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("WINDOW[SY={h}] exceeds u32"),
                    ));
                    None
                }
            },
            None => None,
        };
        let wsx_u32 = match wsx {
            Some(w) => match u32::try_from(w) {
                Ok(w) => Some(w),
                Err(_) => {
                    pending = Some(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("WINDOW[WSX={w}] exceeds u32"),
                    ));
                    None
                }
            },
            None => None,
        };
        let wsy_u32 = match wsy {
            Some(h) => match u32::try_from(h) {
                Ok(h) => Some(h),
                Err(_) => {
                    pending = Some(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("WINDOW[WSY={h}] exceeds u32"),
                    ));
                    None
                }
            },
            None => None,
        };
        let is_new = !self.windows.contains_key(&(no as u8));
        let default_w = if is_new && no != 0 {
            128
        } else {
            self.config.viewport.width
        };
        let default_h = if is_new && no != 0 {
            128
        } else {
            self.config.viewport.height
        };
        let entry = self
            .windows
            .entry(no as u8)
            .or_insert_with(|| WindowState::new(no as u8, None));
        if is_new && no != 0 {
            entry.size = Some(SizeU32 {
                width: sx_u32.unwrap_or(128),
                height: sy_u32.unwrap_or(128),
            });
        } else if sx_u32.is_some() || sy_u32.is_some() {
            let cur = entry.size.unwrap_or(SizeU32 {
                width: default_w,
                height: default_h,
            });
            entry.size = Some(SizeU32 {
                width: sx_u32.unwrap_or(cur.width),
                height: sy_u32.unwrap_or(cur.height),
            });
        }
        if let Some(b) = cgid {
            entry.layer_set = if b.is_empty() {
                None
            } else {
                Some(path::normalize(&b, None, b.ends_with(b"/")).path)
            };
        }
        if let Some(b) = caption {
            entry.caption = b;
        }
        if let Some(v) = fullscreen {
            entry.fullscreen = v;
        }
        if let Some(v) = fullscreen_button {
            entry.fullscreen_button = v;
        }
        if let Some(v) = alpha {
            entry.alpha = v;
        }
        if let Some(v) = e {
            entry.visible = v != 0;
        }
        if let Some(v) = x {
            entry.x = v;
        }
        if let Some(v) = y {
            entry.y = v;
        }
        if let Some(v) = z {
            entry.z = v;
        }
        if let Some(v) = max_mode {
            entry.max_mode = v;
        }
        if let Some(v) = min_mode {
            entry.min_mode = v;
        }
        if wsx_u32.is_some() || wsy_u32.is_some() {
            let logical = entry.size.unwrap_or(SizeU32 {
                width: default_w,
                height: default_h,
            });
            let (cw, ch) = match (wsx_u32, wsy_u32) {
                (Some(w), Some(h)) => (w, h),
                (Some(w), None) => {
                    let h = if logical.width > 0 {
                        (u64::from(logical.height) * u64::from(w) / u64::from(logical.width)) as u32
                    } else {
                        logical.height
                    };
                    (w, h)
                }
                (None, Some(h)) => {
                    let w = if logical.height > 0 {
                        (u64::from(logical.width) * u64::from(h) / u64::from(logical.height)) as u32
                    } else {
                        logical.width
                    };
                    (w, h)
                }
                (None, None) => unreachable!(),
            };
            entry.outer_size = Some(SizeU32 {
                width: cw,
                height: ch,
            });
        }
        if let Some(v) = minimized {
            entry.minimized = v != 0;
        }
        if let Some(v) = close_mode {
            entry.close_mode = v;
        }

        self.windows_rev = self.windows_rev.wrapping_add(1);
        if let Some(d) = pending {
            self.push_diag("WINDOW", d);
        }
    }

    fn apply_windowend(&mut self, args: &[ArgValue]) {
        let resolved = self.resolved_owned("WINDOWEND", args);
        let mut no: Option<i64> = None;
        for r in resolved {
            let Some(name) = r.name.as_deref() else {
                self.arg_slot_missing("WINDOWEND", r.slot);
                continue;
            };
            if name == "NO" {
                no = int_arg(&r.value);
            }
        }
        let no = no.unwrap_or(0);
        if no == 0 {
            self.push_diag(
                "WINDOWEND",
                error::recoverable(
                    error::code::WINDOW_UNSUPPORTED,
                    "WINDOWEND cannot delete the main window (manual window/windowend.html)",
                ),
            );
            return;
        }
        if !(1..=3).contains(&no) {
            self.push_diag(
                "WINDOWEND",
                error::recoverable(
                    error::code::WINDOW_UNSUPPORTED,
                    format!("WINDOWEND[NO={no}] outside the manual's 1..3"),
                ),
            );
            return;
        }
        self.windows.remove(&(no as u8));
        self.windows_rev = self.windows_rev.wrapping_add(1);
    }

    fn apply_cg(&mut self, args: &[ArgValue]) {
        let probe = self.config.cg_timing;
        if !probe {
            return self.apply_cg_inner(args);
        }
        let t0 = std::time::Instant::now();
        self.apply_cg_inner(args);
        let after = (self.copy_log.len(), self.image_log.len(), self.nodes.len());
        let us = t0.elapsed().as_micros();

        if us >= 200 {
            self.push_diag(
                "CG",
                error::verbose(
                    error::code::PERF,
                    format!(
                        "[cg] slow cmd copy_log={} image_log={} nodes={}",
                        after.0, after.1, after.2
                    ),
                ),
            );
        }
    }

    pub(crate) fn apply_numbered_cg(&mut self, batch: yu_rt::event::NumberedCg<'_>) {
        let property = self
            .cg_names
            .get(usize::from(batch.slot))
            .and_then(Option::as_ref)
            .filter(|name| matches!(name.as_ref(), "LINT" | "LINT2") && !cg_file_trace())
            .cloned();
        let simple_prefix = !batch.prefix.is_empty()
            && !batch.prefix.starts_with(b":")
            && !batch.prefix.contains(&b'/')
            && !batch.suffix.contains(&b'/')
            && batch.suffix.last().is_some_and(u8::is_ascii_digit);
        let mut path = Vec::with_capacity(64);
        path.extend_from_slice(b":/W0/");
        let base = path.len();
        path.extend_from_slice(batch.prefix);
        let start = path.len();
        if !batch.names.is_empty() {
            self.frame = batch.frame;
        }
        let mut changed = false;
        for (i, name) in batch.names.iter().enumerate() {
            path.truncate(start);
            path.extend_from_slice(name);
            path.extend_from_slice(batch.suffix);
            let value = (i + 1) as i64;
            if let Some(property) = &property {
                if simple_prefix && !name.contains(&b'/') {
                    if let Some(node) = self
                        .nodes
                        .get_mut(path.as_slice())
                        .filter(|n| n.accepts_fast_cg(false))
                    {
                        changed |= matches!(node.set_number(property, value), FastCg::Changed);
                        continue;
                    }
                }
            }
            if changed {
                self.invalidate_frame();
                changed = false;
            }
            let arg = ArgValue::new(batch.slot, Value::Int(value));
            self.apply_cg_parts(
                &path[base..],
                None,
                &[arg],
                batch.frame,
                Some(batch.script),
                Some(batch.pc),
            );
        }
        if changed {
            self.invalidate_frame();
        }
    }

    pub fn apply_cg_parts(
        &mut self,
        id: &[u8],
        idno: Option<i64>,
        args: &[ArgValue],
        frame: u64,
        script: Option<u32>,
        pc: Option<u32>,
    ) {
        self.frame = frame;
        match self.try_apply_cg_fast(id, idno, args) {
            FastCg::NoOp => return,
            FastCg::Changed => {
                self.invalidate_frame();
                return;
            }
            FastCg::Miss => {}
        }
        self.invalidate_frame();
        self.cur_call = script.zip(pc);
        self.cur_call_cmd.clear();
        self.cur_call_cmd.push_str("CG");
        let mut params: smallvec::SmallVec<[(std::rc::Rc<str>, EngineValue, bool); 8]> =
            smallvec::SmallVec::new();
        let mut compound: smallvec::SmallVec<[(std::rc::Rc<str>, u8); 8]> =
            smallvec::SmallVec::new();
        for a in args {
            let Some(name) = self.cg_names.get(usize::from(a.slot)).cloned().flatten() else {
                self.arg_slot_missing("CG", a.slot);
                continue;
            };
            if a.compound > 2 {
                compound.push((name.clone(), a.compound));
            }
            params.push((name, EngineValue::from_value(&a.value), a.offset));
        }
        self.apply_cg_resolved_with_compound(id, idno, &params, &compound);
        self.cur_call = None;
    }

    fn try_apply_cg_fast(&mut self, id: &[u8], idno: Option<i64>, args: &[ArgValue]) -> FastCg {
        if cg_file_trace() || args.iter().any(|arg| arg.compound > 2) {
            return FastCg::Miss;
        }
        let mut path_buf = smallvec::SmallVec::<[u8; 64]>::new();
        let is_dir = path::normalize_into(id, idno, id.ends_with(b"/"), &mut path_buf);
        let Some(node) = self.nodes.get_mut(path_buf.as_slice()) else {
            return FastCg::Miss;
        };
        if !node.accepts_fast_cg(is_dir) {
            return FastCg::Miss;
        }
        if let [arg] = args {
            if let Some(name) = self
                .cg_names
                .get(usize::from(arg.slot))
                .and_then(Option::as_ref)
            {
                if matches!(&**name, "LINT" | "LINT2") {
                    if let Value::Int(value) = arg.value {
                        return node.set_number(name, value);
                    }
                }
            }
        }
        let prev_alpha = node.layer.alpha;
        let prev_pending_visible = (node.layer.pending_visible, node.layer.pending_visible_dirty);
        let prev_pending_alpha = (node.layer.pending_alpha, node.layer.pending_alpha_dirty);
        let prev_x = node.layer.transform.x;
        let prev_y = node.layer.transform.y;
        let prev_z = node.layer.z;

        let mut pending_visible = prev_pending_visible;
        let mut pending_alpha = prev_pending_alpha;
        let mut x = prev_x;
        let mut y = prev_y;
        let mut z = prev_z;
        let mut has_z = false;

        for a in args {
            let Some(name) = self
                .cg_names
                .get(usize::from(a.slot))
                .and_then(Option::as_deref)
            else {
                return FastCg::Miss;
            };
            match name {
                "ID" | "IDNO" => {}
                "E" => {
                    let Some(n) = int_arg(&a.value) else {
                        return FastCg::Miss;
                    };
                    pending_visible = (n != 0, true);
                }
                "A" => {
                    let Some(n) = int_arg(&a.value) else {
                        return FastCg::Miss;
                    };
                    let base = if a.offset { i64::from(prev_alpha) } else { 0 };
                    pending_alpha = (base.saturating_add(n).clamp(0, 256) as i16, true);
                }
                "X" => {
                    let v = match &a.value {
                        Value::Int(i) => *i as f64,
                        Value::Float(f) => trunc_f64_to_i64(*f) as f64,
                        Value::Str(_) => return FastCg::Miss,
                    };
                    x = if a.offset { x + v } else { v };
                }
                "Y" => {
                    let v = match &a.value {
                        Value::Int(i) => *i as f64,
                        Value::Float(f) => trunc_f64_to_i64(*f) as f64,
                        Value::Str(_) => return FastCg::Miss,
                    };
                    y = if a.offset { y + v } else { v };
                }
                "Z" => {
                    let n = match &a.value {
                        Value::Int(i) => *i,
                        Value::Float(f) => trunc_f64_to_i64(*f),
                        _ => return FastCg::Miss,
                    };
                    z = if a.offset { z + n } else { n };
                    has_z = true;
                }
                _ => return FastCg::Miss,
            }
        }

        let layer_id = node.layer.id.clone();
        let needs_z_reinsert =
            has_z && (z != prev_z || self.has_later_same_z_sibling(&layer_id, z));
        if pending_visible == prev_pending_visible
            && pending_alpha == prev_pending_alpha
            && x.to_bits() == prev_x.to_bits()
            && y.to_bits() == prev_y.to_bits()
            && !needs_z_reinsert
        {
            return FastCg::NoOp;
        }
        let next_seq = needs_z_reinsert.then(|| self.next_seq());
        let node = self
            .nodes
            .get_mut(&layer_id)
            .expect("node verified present above");
        let layer = Arc::make_mut(&mut node.layer);
        (layer.pending_visible, layer.pending_visible_dirty) = pending_visible;
        (layer.pending_alpha, layer.pending_alpha_dirty) = pending_alpha;
        layer.transform.x = x;
        layer.transform.y = y;
        layer.z = z;
        if let Some(seq) = next_seq {
            layer.seq = seq;
            self.invalidate_order(&layer_id);
        }
        FastCg::Changed
    }

    fn apply_cg_inner(&mut self, args: &[ArgValue]) {
        let mut id: Option<&[u8]> = None;
        let mut idno: Option<i64> = None;

        let mut params: smallvec::SmallVec<[(std::rc::Rc<str>, EngineValue, bool); 8]> =
            smallvec::SmallVec::new();
        let mut compound: smallvec::SmallVec<[(std::rc::Rc<str>, u8); 8]> =
            smallvec::SmallVec::new();
        for a in args {
            let Some(name) = self.cg_names.get(usize::from(a.slot)).cloned().flatten() else {
                self.arg_slot_missing("CG", a.slot);
                continue;
            };
            if a.compound > 2 {
                compound.push((name.clone(), a.compound));
            }
            match &*name {
                "ID" => match &a.value {
                    Value::Str(b) => id = Some(b.as_slice()),
                    _ => self.arg_type("CG", "ID", "string", &a.value),
                },
                "IDNO" => match int_arg(&a.value) {
                    Some(n) => idno = Some(n),
                    None => self.arg_type("CG", "IDNO", "integer", &a.value),
                },
                _ => params.push((name, EngineValue::from_value(&a.value), a.offset)),
            }
        }
        let Some(id) = id else {
            self.push_diag(
                "CG",
                error::recoverable(
                    error::code::ARG_MISSING,
                    "CG missing ID (cannot locate the layer)",
                ),
            );
            return;
        };
        self.apply_cg_resolved_with_compound(id, idno, &params, &compound);
    }

    #[cfg(test)]
    fn apply_cg_resolved(
        &mut self,
        id: &[u8],
        idno: Option<i64>,
        params: &[(std::rc::Rc<str>, EngineValue, bool)],
    ) {
        self.apply_cg_resolved_with_compound(id, idno, params, &[]);
    }

    fn apply_cg_resolved_with_compound(
        &mut self,
        id: &[u8],
        idno: Option<i64>,
        params: &[(std::rc::Rc<str>, EngineValue, bool)],
        compound: &[(std::rc::Rc<str>, u8)],
    ) {
        let mut file_diags = Vec::new();
        let mut file = take_file(params, &mut file_diags);

        if cg_file_trace() {
            let at = self
                .cur_call
                .map(|(script, pc)| format!("s{script}@{pc}"))
                .unwrap_or_else(|| "?-@?".into());
            let key = match &file {
                Some(TextureRef::Asset(k)) => String::from_utf8_lossy(k).into_owned(),
                Some(TextureRef::SolidBlack1x1) => "<solid1x1>".into(),
                None => "<none>".into(),
                _ => "<other>".into(),
            };
            self.push_diag(
                "CG",
                error::info(
                    error::code::TEXTURE_MISSING,
                    format!(
                        "[cg-file] at={at} ID=`{}` key=`{key}`",
                        String::from_utf8_lossy(&id)
                    ),
                ),
            );
        }

        let empty_file = matches!(&file, Some(TextureRef::SolidBlack1x1));
        let dir_shaped_file = matches!(&file, Some(TextureRef::Asset(k))
            if k.last().is_some_and(|b| *b == b'/' || *b == 0x5c));
        if dir_shaped_file {
            if cg_file_trace() {
                let at = self
                    .cur_call
                    .map(|(script, pc)| format!("s{script}@{pc}"))
                    .unwrap_or_else(|| "?-@?".into());
                let key = match &file {
                    Some(TextureRef::Asset(k)) => String::from_utf8_lossy(k).into_owned(),
                    _ => String::new(),
                };
                self.push_diag(
                    "CG",
                    error::info(
                        error::code::TEXTURE_MISSING,
                        format!(
                            "[cg-file-dir] at={at} ID=`{}` key=`{key}` ⇒ solid 1x1 blank surface",
                            String::from_utf8_lossy(&id)
                        ),
                    ),
                );
            }
            file = Some(TextureRef::SolidBlack1x1);
        }
        let trailing = id.ends_with(b"/");
        let mut path_buf = smallvec::SmallVec::<[u8; 64]>::new();
        let is_dir = path::normalize_into(id, idno, trailing, &mut path_buf);
        for d in file_diags {
            self.push_diag("CG", d);
        }

        let (existing, parsed_path) = match self.nodes.get(path_buf.as_slice()) {
            Some(node) => (Some(node.layer.is_group()), node.layer.id.clone()),
            None => (None, LayerId::from_slice(&path_buf)),
        };
        let parsed = path::ParsedPath {
            path: parsed_path,
            is_dir,
        };
        if is_dir {
            if existing == Some(false) {
                self.push_diag(
                    "CG",
                    error::recoverable(
                        error::code::LAYER_KIND,
                        format!(
                            "`{}` is already an image layer; cannot be used as a layer group",
                            parsed.path.display()
                        ),
                    ),
                );
                return;
            }
            if existing.is_none() {
                self.create_group(&parsed.path);
            }
            if file.is_some() {
                self.push_diag(
                    "CG",
                    error::unimplemented(
                        error::code::LAYER_KIND,
                        "FILE applies to image layers only; layer groups ignore FILE",
                    ),
                );
            }
            let has_z = existing.is_some() && params.iter().any(|(name, _, _)| &**name == "Z");
            let (diags, prev_z, new_z, alpha_changed) = {
                let node = self
                    .nodes
                    .get_mut(&parsed.path)
                    .expect("group just ensured");
                let prev = (node.layer.alpha > 0, node.layer.z);
                let diags = apply_layer_params(
                    Arc::make_mut(&mut node.layer),
                    params,
                    compound,
                    true,
                    None,
                );
                (
                    diags,
                    prev.1,
                    node.layer.z,
                    (node.layer.alpha > 0) != prev.0,
                )
            };
            let z_reordered = has_z && self.reinsert_z_tail(&parsed.path, prev_z, new_z);
            if alpha_changed || z_reordered || new_z != prev_z {
                self.invalidate_order(&parsed.path);
            }
            for d in diags {
                self.push_diag("CG", d);
            }
            if params
                .iter()
                .any(|(name, _, _)| matches!(&**name, "SX" | "SY"))
            {
                self.flush_pending_ea();
            }
            self.record_mask_op(&parsed.path, params);
            return;
        }

        if existing == Some(true) {
            self.push_diag(
                "CG",
                error::recoverable(
                    error::code::LAYER_KIND,
                    format!(
                        "`{}` is already a layer group; cannot be used as an image layer",
                        parsed.path.display()
                    ),
                ),
            );
            return;
        }

        if let Some(TextureRef::Asset(key)) = &file {
            if !key.is_empty() && !self.preloaded.contains(key) {
                self.preloaded.insert(key.clone());
                self.preload_pending.insert(key.clone());
            }
        }

        if existing.is_none() {
            let has_rid = params.iter().any(|(name, _, _)| &**name == "RID");
            if file.is_none() {
                if has_rid {
                    self.push_diag(
                        "CG",
                        error::unimplemented(
                            error::code::IMAGE_RID_UNSUPPORTED,
                            "CG has only RID and the layer does not exist: the resource-map image provider is not implemented,\
                             official builds the layer via the resource tree; this kernel creates no ghost layers",
                        ),
                    );
                    return;
                }

                if cg_file_trace() {
                    self.push_diag(
                        "CG",
                        error::verbose(
                            error::code::LAYER_MISSING,
                            "CG with neither FILE nor RID and no target layer: YU-RIS 0.474 ignores every property write and creates no node",
                        ),
                    );
                }
                return;
            } else {
                if !params.iter().any(|(name, _, _)| &**name == "Z") {
                    self.push_diag(
                        "CG",
                        error::recoverable(
                            error::code::IMAGE_Z_MISSING,
                            "CG creates a layer only with FILE or RID and Z: Z is missing (engine error 0x18790)",
                        ),
                    );
                    return;
                }
                let texture = file.clone().expect("file checked above");
                self.create_image(&parsed.path, texture, None);
                if empty_file {
                    let layer = Arc::make_mut(
                        &mut self
                            .nodes
                            .get_mut(&parsed.path)
                            .expect("empty file just created the layer")
                            .layer,
                    );
                    layer.kind = LayerKind::Image {
                        size: Some(SizeU32 {
                            width: 1,
                            height: 1,
                        }),
                    };
                    layer.fill = Some([128, 128, 128, 0]);
                    layer.alpha_aware = true;
                }
            }
        } else if let Some(texture) = file {
            let replacement_size = match &texture {
                _ if empty_file => Some(SizeU32 {
                    width: 1,
                    height: 1,
                }),
                TextureRef::Asset(key) => self.asset_sizes.get(key).copied(),
                _ => None,
            };
            let resets_size = empty_file || matches!(&texture, TextureRef::Asset(_));
            let probe = self.config.cg_timing;
            let t0 = std::time::Instant::now();
            if let Some(node) = self.nodes.get_mut(&parsed.path) {
                let layer = Arc::make_mut(&mut node.layer);
                layer.texture = texture;

                layer.display_rect = None;
                if resets_size {
                    layer.kind = LayerKind::Image {
                        size: replacement_size,
                    };
                }

                layer.alpha_aware = empty_file;
                layer.fill = if empty_file {
                    Some([128, 128, 128, 0])
                } else {
                    dir_shaped_file.then_some([0, 0, 0, 0])
                };

                layer.reset_status();
            }
            let t_swap = t0.elapsed();

            let released = self.prune_rebound_image_ops(&parsed.path, true);
            let t_img = t0.elapsed();
            self.prune_copy_log(|c| c.dest == parsed.path || released.contains(&c.id));
            let t_prune = t0.elapsed();
            self.baked_images.borrow_mut().remove(&parsed.path);

            self.glyph_chains.remove(&parsed.path);

            self.layer_tail.remove(&parsed.path);

            self.clear_layer_texts(&parsed.path);
            if probe {
                self.push_diag(
                    "CG",
                    error::verbose(
                        error::code::PERF,
                        format!(
                            "[cgdiff] id={} swap={}us prune={}us image={}us total={}us copy_log={} image_log={} nodes={}",
                            parsed.path.display(),
                            t_swap.as_micros(),
                            (t_prune - t_img).as_micros(),
                            (t_img - t_swap).as_micros(),
                            t0.elapsed().as_micros(),
                            self.copy_log.len(),
                            self.image_log.len(),
                            self.nodes.len()
                        ),
                    ),
                );
            }
        }

        let copy_rect = if params
            .iter()
            .any(|(name, _, _)| &**name == "SX" || &**name == "SY")
        {
            self.nodes.get(&parsed.path).and_then(|n| {
                n.layer
                    .display_rect
                    .map(|id| self.snapshot_display_size(id))
            })
        } else {
            None
        };
        let has_z = existing.is_some() && params.iter().any(|(name, _, _)| &**name == "Z");
        let (diags, prev_z, new_z, alpha_changed) = {
            let node = self
                .nodes
                .get_mut(&parsed.path)
                .expect("layer just ensured");
            let prev = (node.layer.alpha > 0, node.layer.z);
            let diags = apply_layer_params(
                Arc::make_mut(&mut node.layer),
                params,
                compound,
                false,
                copy_rect,
            );
            (
                diags,
                prev.1,
                node.layer.z,
                (node.layer.alpha > 0) != prev.0,
            )
        };
        let z_reordered = has_z && self.reinsert_z_tail(&parsed.path, prev_z, new_z);
        if alpha_changed || z_reordered || new_z != prev_z {
            self.invalidate_order(&parsed.path);
        }
        for d in diags {
            self.push_diag("CG", d);
        }

        if dir_shaped_file {
            if let Some(node) = self.nodes.get_mut(&parsed.path) {
                let layer = Arc::make_mut(&mut node.layer);
                if layer.fill.is_none() {
                    layer.fill = Some([0, 0, 0, 0]);
                }
            }
        }
        if empty_file {
            self.publish_empty_file_canvas(&parsed.path);
        }
        self.record_mask_op(&parsed.path, params);

        if cg_file_trace() {
            if let Some(node) = self.nodes.get(&parsed.path) {
                let l = &node.layer;
                let size = l.image_size();
                self.push_diag(
                    "CG",
                    error::verbose(
                        error::code::PERF,
                        format!(
                            "[cg-state] `{}` a={} vis={} z={} pos=({},{}) size={:?}",
                            parsed.path.display(),
                            l.alpha,
                            l.visible,
                            l.z,
                            l.transform.x,
                            l.transform.y,
                            size
                        ),
                    ),
                );
            }
        }
    }

    fn publish_empty_file_canvas(&mut self, path: &LayerId) {
        let Some(size) = self
            .nodes
            .get(path)
            .and_then(|node| node.layer.image_size())
        else {
            return;
        };
        let Some(fill) = crate::FrozenFill::empty_file_canvas(size) else {
            return;
        };
        let id = CopyId(self.next_copy());
        self.frozen_pixels.insert(
            id,
            FrozenVersion {
                owner: path.clone(),
                surface: crate::FrozenSurface::Fill(fill),
                tinted_glyph: false,
            },
        );
        let layer = Arc::make_mut(
            &mut self
                .nodes
                .get_mut(path)
                .expect("empty file layer exists")
                .layer,
        );
        layer.texture = TextureRef::Snapshot(id);
        layer.fill = None;

        layer.alpha_aware = true;
    }

    fn record_mask_op(
        &mut self,
        target: &LayerId,
        params: &[(std::rc::Rc<str>, EngineValue, bool)],
    ) {
        let Some(mask_raw) = find_str(params, "MID") else {
            return;
        };
        if mask_raw.is_empty() {
            return;
        }
        let mask_path = path::normalize(&mask_raw, None, false).path;
        let Some(target_node) = self.nodes.get(target) else {
            return;
        };
        let target_is_group = target_node.layer.is_group();
        let target_size = target_node.layer.image_size();
        let target_alpha = target_node.layer.alpha;
        if target_is_group {
            self.push_diag(
                "CG",
                error::recoverable(
                    error::code::MASK_UNSUPPORTED,
                    "layer-group MID: the composite surface alpha write path is not implemented; the base image keeps drawing",
                ),
            );
            return;
        }
        let mask_texture = self
            .nodes
            .get(&mask_path)
            .map(|n| n.layer.texture.clone())
            .filter(|t| {
                matches!(
                    t,
                    TextureRef::Asset(_)
                        | TextureRef::Snapshot(_)
                        | TextureRef::SolidBlack1x1
                        | TextureRef::Movie { .. }
                )
            });
        let seq = self.next_texture_seq();
        let mask_size = self.layer(&mask_path).and_then(Layer::image_size);
        let mask = self.layer_surface(&mask_path);
        let mismatch = target_size.zip(mask_size).is_some_and(|(t, m)| t != m)
            || mask.as_ref().is_some_and(|m| {
                self.layer_surface(target)
                    .is_some_and(|t| t.canvas() != m.canvas())
            });
        if mismatch
            || mask
                .as_ref()
                .is_some_and(|m| self.update_surface(target, Some(true), SurfaceEdit::Mask(m)))
        {
            let node = self.nodes.get_mut(target).expect("mask target");
            Arc::make_mut(&mut node.layer).mask = None;
            if mismatch {
                self.push_diag(
                    "CG",
                    error::recoverable(
                        error::code::MASK_UNSUPPORTED,
                        "MID not composited (gfx.mask.size.mismatch); the base image keeps drawing",
                    ),
                );
            } else {
                self.glyph_chains.remove(target);
            }
            return;
        }
        let status = if mask_texture.is_some() {
            OpStatus::Executable
        } else {
            OpStatus::Unimplemented("gfx.mask.source.unsupported")
        };
        let source_alpha = self
            .nodes
            .get(&mask_path)
            .map(|n| n.layer.alpha)
            .unwrap_or(256);

        let target_base = self.image_target_base(&target);
        let snapshot_texts = self.source_text_snapshot(&mask_path);

        self.push_image_log(ImageOp {
            seq,
            source: mask_path.clone(),
            source2: None,
            source3: None,
            source_texture: mask_texture,
            target_base,
            target: Some(target.clone()),
            texts: if mask_path == *target {
                Vec::new()
            } else {
                snapshot_texts.0
            },
            texts_signature: if mask_path == *target {
                0
            } else {
                snapshot_texts.1
            },
            action: ImageAction::Other("mask_alpha"),
            set: None,
            set2: None,
            set_str: None,
            sx: None,
            sy: None,
            x: None,
            y: None,
            x2: None,
            y2: None,
            region_from_fixed: false,
            alpha_aware: false,
            source_alpha,
            target_alpha,
            resize_base: None,
            status,
        });
        if status == OpStatus::Executable {
            if let Some(node) = self.nodes.get_mut(target) {
                Arc::make_mut(&mut node.layer).alpha_aware = true;
            }
        } else if let OpStatus::Unimplemented(reason) = status {
            self.push_diag(
                "CG",
                error::recoverable(
                    error::code::MASK_UNSUPPORTED,
                    format!("MID not composited ({reason}); the base image keeps drawing"),
                ),
            );
        }
    }

    fn apply_cgend(&mut self, args: &[ArgValue]) {
        let mut id: Option<&[u8]> = None;
        let mut idno: Option<i64> = None;
        for a in args {
            let Some(name) = self.cgend_names.get(usize::from(a.slot)).cloned().flatten() else {
                self.arg_slot_missing("CGEND", a.slot);
                continue;
            };
            match &*name {
                "ID" => match &a.value {
                    Value::Str(b) => id = Some(b.as_slice()),
                    _ => self.arg_type("CGEND", "ID", "string", &a.value),
                },
                "IDNO" => match int_arg(&a.value) {
                    Some(n) => idno = Some(n),
                    None => self.arg_type("CGEND", "IDNO", "integer", &a.value),
                },
                _ => {}
            }
        }
        let Some(id) = id else {
            self.push_diag(
                "CGEND",
                error::recoverable(error::code::ARG_MISSING, "CGEND missing ID"),
            );
            return;
        };
        let mut path_buf = smallvec::SmallVec::<[u8; 64]>::new();
        path::normalize_into(id, idno, id.ends_with(b"/"), &mut path_buf);
        if path_buf.as_slice() == b":/" {
            self.push_diag(
                "CGEND",
                error::recoverable(error::code::LAYER_INVALID_ID, "cannot delete the root `:/`"),
            );
            return;
        }
        let Some(existing_id) = self
            .nodes
            .get(path_buf.as_slice())
            .map(|n| n.layer.id.clone())
        else {
            self.push_diag(
                "CGEND",
                error::verbose(
                    error::code::LAYER_ALREADY_ABSENT,
                    "deleting layer that never existed (idempotent no-op)",
                ),
            );
            return;
        };
        let removed = self.remove_subtree(&existing_id);

        self.pending_removed.extend(removed.iter().cloned());

        if self.text_draws.keys().any(|id| removed.contains(id)) {
            self.text_draws.retain(|id, _| !removed.contains(id));
            self.bump_text_draws();
        }
        if self
            .text_surface
            .layer
            .as_ref()
            .is_some_and(|layer| removed.contains(layer))
        {
            let rev = self.text_surface.rev.wrapping_add(1);
            self.text_surface = TextSurface {
                rev,
                ..TextSurface::default()
            };
            self.text_pending = None;
        }
        if existing_id.as_bytes() == b":/W0" && !self.nodes.contains_key(b":/W0".as_slice()) {
            self.ensure_w0();
        }
    }

    fn apply_cgact(&mut self, args: &[ArgValue]) {
        let mut ids: [Option<&[u8]>; 4] = [None, None, None, None];
        let mut idnos: [Option<i64>; 4] = [None, None, None, None];
        let mut params: smallvec::SmallVec<[(std::rc::Rc<str>, EngineValue, bool); 8]> =
            smallvec::SmallVec::new();
        for a in args {
            let Some(name) = self.cgact_names.get(usize::from(a.slot)).cloned().flatten() else {
                self.arg_slot_missing("CGACT", a.slot);
                continue;
            };
            let idx = match &*name {
                "ID" => Some(0),
                "ID2" => Some(1),
                "ID3" => Some(2),
                "ID4" => Some(3),
                _ => None,
            };
            if let Some(i) = idx {
                match &a.value {
                    Value::Str(b) => ids[i] = Some(b.as_slice()),
                    _ => self.arg_type("CGACT", &name, "string", &a.value),
                }
                continue;
            }
            let idx = match &*name {
                "IDNO" => Some(0),
                "IDNO2" => Some(1),
                "IDNO3" => Some(2),
                "IDNO4" => Some(3),
                _ => None,
            };
            if let Some(i) = idx {
                match int_arg(&a.value) {
                    Some(n) => idnos[i] = Some(n),
                    None => self.arg_type("CGACT", &name, "integer", &a.value),
                }
                continue;
            }
            params.push((name, EngineValue::from_value(&a.value), a.offset));
        }

        let mut paths: [Option<LayerId>; 4] = Default::default();
        for (index, id) in ids.into_iter().enumerate() {
            if let Some(bytes) = id {
                paths[index] = Some(
                    self.path_interner
                        .normalize(bytes, idnos[index], bytes.ends_with(b"/"))
                        .path,
                );
            }
        }
        let Some(source) = paths[0].clone() else {
            self.push_diag(
                "CGACT",
                error::recoverable(error::code::ARG_MISSING, "CGACT missing ID"),
            );
            return;
        };
        if ids[0].is_some_and(|id| id.ends_with(b"/")) {
            self.flush_pending_ea();
        }
        let dest = paths[1].clone().unwrap_or_else(|| source.clone());

        let is_transition = flag(&params, "TRANSITION") || flag(&params, "TRANSITION2");
        if !is_transition && (paths[2].is_some() || paths[3].is_some()) {
            self.push_diag(
                "CGACT",
                error::verbose(
                    error::code::PARAM_NONVISUAL,
                    "ID3/ID4 are consumed by TRANSITION/TRANSITION2 only; official does not read them outside those actions",
                ),
            );
        }
        let selected = selected_cgact_action(&params);

        let set = find_value(&params, "SET");
        let set2 = find_value(&params, "SET2");
        let set_str = find_str(&params, "SETSTR");
        let bno = find_int(&params, "BNO");

        let fixed_px = |name: &str| find_f64(&params, name).map(|v| v / 100.0);

        let uses_fixed_region = ["FX", "FY", "FX2", "FY2"]
            .iter()
            .any(|n| find_f64(&params, n).is_some());
        let px = |name_int: &str, name_fixed: &str| -> Option<f64> {
            find_f64(&params, name_int).or_else(|| fixed_px(name_fixed))
        };

        let edge_px = |name: &str| -> Option<f64> {
            if selected == Some("RESIZE") {
                find_f64(&params, name)
            } else {
                None
            }
        };
        let mut x = px("X", "FX").or_else(|| edge_px("LEFT"));
        let mut y = px("Y", "FY").or_else(|| edge_px("TOP"));
        let mut x2 = px("X2", "FX2").or_else(|| edge_px("RIGHT"));
        let mut y2 = px("Y2", "FY2").or_else(|| edge_px("BOTTOM"));

        let active = active_params(&params);
        let raw_region = [
            "RESIZE",
            "MERGE",
            "MERGE2",
            "TRANSITION",
            "TRANSITION2",
            "XOR",
            "AND",
            "SIZE",
            "SIZE2",
            "SIZE3",
            "SIZE4",
            "SIZE5",
        ]
        .iter()
        .any(|name| active.contains(name));
        if !raw_region {
            if let Some(size) = self.layer_surface_size(&source) {
                let max_x = f64::from(size.width.saturating_sub(1));
                let max_y = f64::from(size.height.saturating_sub(1));
                x = x.map(|v| v.round().clamp(0.0, max_x));
                y = y.map(|v| v.round().clamp(0.0, max_y));
                x2 = x2.map(|v| v.round().clamp(0.0, max_x));
                y2 = y2.map(|v| v.round().clamp(0.0, max_y));
            }
        }

        let sx = find_f64(&params, "SX").or_else(|| find_f64(&params, "FSX").map(|v| v / 100.0));
        let sy = find_f64(&params, "SY").or_else(|| find_f64(&params, "FSY").map(|v| v / 100.0));

        match selected {
            Some("COPY" | "COPY2" | "TEXCOPY" | "TEXSSCOPY") => {
                let kind = match selected.unwrap() {
                    "COPY" => CopyKind::Copy,
                    "COPY2" => CopyKind::Copy2,
                    "TEXCOPY" => CopyKind::TexCopy,
                    _ => CopyKind::TexSsCopy,
                };
                self.cgact_copy(kind, &source, &dest, x, y, x2, y2);
                return;
            }
            Some("TRANSITION") => {
                let blend = set.as_ref().and_then(EngineValue::as_int).unwrap_or(0);
                self.cgact_transition(
                    &source,
                    paths[1].clone(),
                    paths[2].clone(),
                    None,
                    blend,
                    None,
                    x,
                    y,
                    false,
                );
                return;
            }
            Some("TRANSITION2") => {
                let blend = set.as_ref().and_then(EngineValue::as_int).unwrap_or(0);
                let blend2 = set2.as_ref().and_then(EngineValue::as_int).unwrap_or(0);
                self.cgact_transition(
                    &source,
                    paths[1].clone(),
                    paths[3].clone(),
                    paths[2].clone(),
                    blend,
                    Some(blend2),
                    x,
                    y,
                    true,
                );
                return;
            }
            Some("SWAP" | "SWAP2") => {
                self.cgact_swap(&source, &dest, selected == Some("SWAP"));
                return;
            }
            Some("TEXT") => {
                if let Some(n) = bno {
                    self.select_style_slot(n);
                }
                self.cgact_text(&source, set, set_str.map(|b| b.to_vec()), x, y, bno);
                return;
            }
            Some(name) => {
                if let Some(action) = image_action(name) {
                    self.cgact_image(
                        name,
                        action,
                        &source,
                        paths[1].clone(),
                        set,
                        set2,
                        set_str.map(|b| b.to_vec()),
                        sx,
                        sy,
                        x,
                        y,
                        x2,
                        y2,
                        uses_fixed_region,
                    );
                    return;
                }
            }
            None => {}
        }
        if selected.is_none() {
            if let Some(n) = bno {
                self.select_style_slot(n);
                return;
            }
        }

        if !params.is_empty() {
            self.push_diag(
                "CGACT",
                error::verbose(
                    error::code::IMAGEOP_UNSUPPORTED,
                    "CGACT without action arguments: coordinates only, nothing to do",
                ),
            );
        }
    }

    fn copy_source_unresolvable(&self, c: &CopyOp) -> bool {
        if c.has_frozen_empty_source() {
            return false;
        }
        let Some(layer) = (match &c.source {
            CopySource::Layer(id) => self.nodes.get(id),
            _ => None,
        }) else {
            return false;
        };
        if layer.layer.is_group() {
            return false;
        }
        let texture = match &c.source_texture {
            Some(t) if layer.layer.texture != *t => t,
            _ => &layer.layer.texture,
        };
        match texture {
            TextureRef::Snapshot(id) => !self.snapshot_materializable(*id, 8),
            TextureRef::None => true,
            _ => false,
        }
    }

    fn snapshot_materializable(&self, id: CopyId, depth: u8) -> bool {
        if self.frozen_pixels.contains_key(&id) || self.baked_copies.borrow().contains(&id) {
            return true;
        }
        if self.screen_snapshots.contains_key(&id) {
            return true;
        }
        let Some(copy) = self.copy_log.iter().rev().find(|c| c.id == id) else {
            return false;
        };
        if copy.status != OpStatus::Executable || depth == 0 {
            return false;
        }
        match &copy.source_texture {
            Some(TextureRef::Snapshot(pid)) => self.snapshot_materializable(*pid, depth - 1),
            Some(TextureRef::None) => copy.has_frozen_empty_source(),
            Some(_) => true,
            None => match &copy.source {
                CopySource::Layer(l) | CopySource::Group(l) => self.nodes.contains_key(l),
                CopySource::Screen(_) => true,
            },
        }
    }

    fn copy_target_is_clear(&self, dest: &LayerId) -> bool {
        if self.layer_fill(dest).is_some_and(|fill| {
            fill.rgba == [0; 4] && (fill.covered == fill.canvas || fill.padding == [0; 4])
        }) {
            return true;
        }
        let Some(node) = self.nodes.get(dest) else {
            return false;
        };
        if self
            .text_draws
            .get(dest)
            .is_some_and(|texts| !texts.draws.is_empty())
            || (self.text_surface.layer.as_ref() == Some(dest)
                && !self.text_surface.glyphs.is_empty())
        {
            return false;
        }
        let Some(clear) = self
            .image_log
            .iter()
            .rev()
            .find(|op| op.target.as_ref().unwrap_or(&op.source) == dest)
        else {
            return false;
        };
        clear.status == OpStatus::Executable
            && clear.action == ImageAction::RectPaint3
            && clear
                .target_base
                .as_ref()
                .is_some_and(|base| base.texture == node.layer.texture)
            && !clear.region_from_fixed
            && clear.x.is_none()
            && clear.y.is_none()
            && clear.x2.is_none()
            && clear.y2.is_none()
            && clear.set.as_ref().and_then(EngineValue::as_int) == Some(0)
            && !self
                .copy_log
                .iter()
                .rev()
                .take_while(|copy| copy.seq > clear.seq)
                .any(|copy| &copy.dest == dest && copy.status == OpStatus::Executable)
    }

    fn snapshot_readers(&self) -> rustc_hash::FxHashMap<CopyId, u64> {
        let mut reads = rustc_hash::FxHashMap::<CopyId, u64>::default();

        for (id, seqs) in &self.snapshot_reads {
            if let Some(&(seq, _)) = seqs.last() {
                reads.insert(*id, seq);
            }
        }
        #[cfg(debug_assertions)]
        {
            let oracle = self.scan_snapshot_readers();
            debug_assert_eq!(
                reads, oracle,
                "the snapshot_reads index disagrees with a full scan (index maintenance missed a log path)"
            );
        }
        for node in self.nodes.values() {
            if let TextureRef::Snapshot(id) = node.layer.texture {
                reads.insert(id, u64::MAX);
            }
        }
        if !self.screen_snapshots.is_empty() {
            for (id, snapshot) in &self.screen_snapshots {
                if snapshot.frame == self.frame {
                    reads.insert(*id, u64::MAX);
                }
            }
        }
        reads
    }

    #[cfg(any(test, debug_assertions))]
    fn scan_snapshot_readers(&self) -> rustc_hash::FxHashMap<CopyId, u64> {
        let mut reads = rustc_hash::FxHashMap::<CopyId, u64>::default();
        {
            let mut note = |id: CopyId, seq: u64| {
                let slot = reads.entry(id).or_default();
                *slot = (*slot).max(seq);
            };
            for op in &self.image_log {
                if op.status != OpStatus::Executable {
                    continue;
                }
                if let Some(TextureRef::Snapshot(id)) = op.source_texture {
                    note(id, op.seq);
                }
            }
            for copy in &self.copy_log {
                if copy.status != OpStatus::Executable {
                    continue;
                }
                if let Some(TextureRef::Snapshot(id)) = copy.source_texture {
                    note(id, copy.seq);
                }
            }
        }
        reads
    }

    fn prune_rebound_image_ops(
        &mut self,
        dest: &LayerId,
        file_reset: bool,
    ) -> rustc_hash::FxHashSet<CopyId> {
        let mut released = rustc_hash::FxHashSet::default();

        if !file_reset && !self.image_target_counts.contains_key(dest) {
            return released;
        }
        if file_reset {
            let mut dropped: Vec<ImageOp> = Vec::new();
            self.image_log.retain(|op| {
                let target = op.target.as_ref().unwrap_or(&op.source);
                let snapshot = match op.source_texture {
                    Some(TextureRef::Snapshot(id)) => Some(id),
                    _ => None,
                };
                if &op.source != target && target == dest {
                    released.extend(snapshot);
                    dropped.push(op.clone());
                    return false;
                }

                let immutable_source = matches!(
                    op.source_texture,
                    Some(TextureRef::Snapshot(_) | TextureRef::Asset(_) | TextureRef::Movie { .. })
                );
                let keep = &op.source != dest || target == dest || immutable_source;
                if !keep {
                    dropped.push(op.clone());
                }
                keep
            });
            for op in &dropped {
                self.index_forget_image(op);
            }
        }

        let reads = self.snapshot_readers();
        let mut dropped: Vec<ImageOp> = Vec::new();
        self.image_log.retain(|op| {
            let target = op.target.as_ref().unwrap_or(&op.source);
            let base = op.target_base.as_ref().map(|base| &base.texture);
            if target != dest {
                let Some(TextureRef::Snapshot(id)) = base else {
                    return true;
                };
                if target != &op.source || reads.contains_key(id) {
                    return true;
                }
                let keep = self
                    .nodes
                    .get(target)
                    .is_some_and(|node| node.layer.texture == TextureRef::Snapshot(*id));
                if !keep {
                    dropped.push(op.clone());
                }
                return keep;
            }
            let keep = matches!(base, Some(TextureRef::Snapshot(id))
                if reads.get(id).is_some_and(|&read| op.seq < read));
            if !keep {
                dropped.push(op.clone());
            }
            keep
        });
        for op in &dropped {
            self.index_forget_image(op);
        }

        released.retain(|id| !reads.contains_key(id));
        released
    }

    fn freeze_transition(
        &self,
        layer: &Layer,
        surface: &crate::FrozenSurface,
    ) -> Result<Option<crate::surface::composite::TransitionInput>, ()> {
        let Some(t) = &layer.transition else {
            return Ok(None);
        };
        let (Some(_), Some(tid)) = (t.fade_value(), t.tid.as_ref()) else {
            return Ok(None);
        };
        if !layer.transform.affine.is_default()
            || self
                .image_log
                .iter()
                .any(|op| op.target.as_ref() == Some(tid))
        {
            return Err(());
        }
        let mask = self.layer_surface(tid).ok_or(())?;
        let full = |surface: &crate::FrozenSurface| match surface {
            crate::FrozenSurface::Fill(fill) => fill.covered == fill.canvas,
            crate::FrozenSurface::Asset(asset) => asset.is_full(),
        };
        if mask.canvas() != surface.canvas() || !full(surface) || !full(&mask) {
            return Err(());
        }
        Ok(Some(crate::surface::composite::TransitionInput {
            mask,
            t: t.t,
            ta: t.ta,
            layer_a: layer.alpha,
        }))
    }

    fn layer_pixel_alpha(&self, layer: &Layer) -> bool {
        layer.alpha_aware
            || match &layer.texture {
                TextureRef::Asset(key) => self.resident_assets.has_alpha_channel(key),
                _ => false,
            }
    }

    fn freeze_composite(
        &self,
        source: &LayerId,
        region: CopyRegion,
    ) -> Option<crate::FrozenSurface> {
        let group = self.nodes.get(source)?;
        let screen = self.is_main_group(source);
        let size = if screen {
            if self.windows.get(&0).is_some_and(|w| !w.visible)
                || self.movie_overlay.is_some()
                || self.subtitle_overlay.is_some()
            {
                return None;
            }
            viewport_to_size(self.config.viewport)
        } else {
            self.set_canvas_size(source, &group.layer)
        };
        let (x0, y0, x1, y1) = region.resolve(size.width, size.height);
        if x0 < 0
            || y0 < 0
            || x1 < x0
            || y1 < y0
            || x1 >= i64::from(size.width)
            || y1 >= i64::from(size.height)
        {
            return None;
        }
        let output = SizeU32 {
            width: (x1 - x0 + 1) as u32,
            height: (y1 - y0 + 1) as u32,
        };
        let clear = if screen {
            self.config.clear.rgba
        } else {
            [0; 4]
        };
        use crate::surface::composite::Composite;
        struct Scope<'a> {
            cache: &'a crate::surface::composite::PendingCache,
            children: std::rc::Rc<[LayerId]>,
            next: usize,
            visible: bool,
            origin: (i64, i64),
            composite: Composite,
        }
        let mut current = Scope {
            cache: &group.composite,
            children: self.child_order(group),
            next: 0,
            visible: false,
            origin: (x0, y0),
            composite: Composite::new(output, clear),
        };
        let mut parents: Vec<(Scope, i64, i64, &Layer)> = Vec::new();
        loop {
            let Some(id) = current.children.get(current.next) else {
                let Some((mut parent, left, top, layer)) = parents.pop() else {
                    break;
                };
                if current.visible {
                    let surface = current.composite.finish(current.cache)?;
                    let extent = surface.canvas();
                    let transition = self.freeze_transition(layer, &surface).ok()?;
                    parent.composite.push(
                        surface,
                        extent,
                        left,
                        top,
                        layer,
                        false,
                        self.config.filter,
                        transition,
                    )?;
                    parent.visible = true;
                }
                current = parent;
                continue;
            };
            current.next += 1;
            let node = self.nodes.get(id)?;
            let layer = &node.layer;
            if !node.children.is_empty() && !layer.is_group() {
                return None;
            }
            if !layer.visible || layer.alpha <= 0 {
                continue;
            }
            let (x, y) = (layer.transform.x, layer.transform.y);
            if layer.status != LayerStatus::Executable
                || layer.blend.needs_shader()
                || layer.blend.engine_effective() != layer.blend
                || (layer.transform.affine.cx != 0.0
                    || layer.transform.affine.cy != 0.0
                    || layer.transform.affine.rx != 0.0
                    || layer.transform.affine.ry != 0.0
                    || layer.transform.affine.has_unimplemented_effect_fields()
                    || !layer.transform.affine.bx.is_finite()
                    || !layer.transform.affine.by.is_finite()
                    || (layer.transform.affine.bx / 10000.0).fract() != 0.0
                    || (layer.transform.affine.by / 10000.0).fract() != 0.0)
                || x.fract() != 0.0
                || y.fract() != 0.0
                || layer.mask.is_some()
                || layer.clip.is_some()
                || !layer.parts.is_empty()
            {
                return None;
            }
            let left = (x as i64).checked_sub(current.origin.0)?;
            let top = (y as i64).checked_sub(current.origin.1)?;
            if layer.is_group() {
                if self.is_main_group(id) || self.surface_has_pending_draws(id) {
                    return None;
                }
                let size = self.set_canvas_size(id, layer);
                if size.width == 0 || size.height == 0 {
                    return None;
                }
                let child = Scope {
                    cache: &node.composite,
                    children: self.child_order(node),
                    next: 0,
                    visible: false,
                    origin: (0, 0),
                    composite: Composite::new(size, [0; 4]),
                };
                parents.push((current, left, top, layer));
                current = child;
                continue;
            }
            let surface = self.layer_surface(id)?;
            let extent = if layer.blend == BlendMode::Normal
                && !matches!(layer.texture, TextureRef::SolidBlack1x1)
            {
                surface.size()
            } else {
                surface.canvas()
            };
            let transition = self.freeze_transition(layer, &surface).ok()?;
            current.composite.push(
                surface,
                extent,
                left,
                top,
                layer,
                self.layer_pixel_alpha(layer),
                self.config.filter,
                transition,
            )?;
            current.visible = true;
        }
        if screen && !current.visible {
            return None;
        }
        current.composite.finish(current.cache)
    }

    #[allow(clippy::too_many_arguments)]
    fn cgact_copy(
        &mut self,
        kind: CopyKind,
        source: &LayerId,
        dest: &LayerId,
        x: Option<f64>,
        y: Option<f64>,
        x2: Option<f64>,
        y2: Option<f64>,
    ) {
        let source_flag = self
            .nodes
            .get(source)
            .and_then(|node| match &node.layer.texture {
                TextureRef::Asset(key) => Some(self.resident_assets.has_alpha_channel(key)),
                _ => None,
            });
        if let Some(flag) = source_flag {
            let layer = Arc::make_mut(&mut self.nodes.get_mut(source).expect("source node").layer);
            layer.alpha_aware = flag;
        }
        let source_missing = !self.nodes.contains_key(source);
        let source_is_group = self.nodes.get(source).is_some_and(|n| n.layer.is_group());
        let blank_if_source_missing = kind == CopyKind::Copy2
            && !source_is_group
            && source != dest
            && x.is_none()
            && y.is_none()
            && x2.is_none()
            && y2.is_none()
            && self.copy_target_is_clear(dest);
        if source_missing {
            if !blank_if_source_missing {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!("copy source `{}` does not exist", source.display()),
                    ),
                );
                return;
            }

            self.push_diag(
                "CGACT",
                error::verbose(
                    error::code::LAYER_MISSING,
                    format!(
                        "copy source `{}` does not exist: keeping the cleared target's transparent result",
                        source.display()
                    ),
                ),
            );
        }

        let source_is_screen = source_is_group && self.is_main_group(source);
        let texture_copy = matches!(kind, CopyKind::TexCopy | CopyKind::TexSsCopy);
        let region = if x.is_some() || y.is_some() || x2.is_some() || y2.is_some() {
            CopyRegion::Partial {
                x: x.map(|v| v.round() as i64),
                y: y.map(|v| v.round() as i64),
                x2: x2.map(|v| v.round() as i64),
                y2: y2.map(|v| v.round() as i64),
            }
        } else {
            CopyRegion::Full
        };
        let sheet = if !texture_copy
            && !source_is_group
            && source != dest
            && region.is_glyph_cell()
            && !self.nodes.get(dest).is_some_and(|n| n.layer.is_group())
        {
            match self.freeze_glyph_input(source, region) {
                Ok(surface) => surface,
                Err(()) => {
                    self.push_diag(
                        "CGACT",
                        error::recoverable(
                            error::code::COPY_SOURCE_GONE,
                            format!(
                                "could not freeze glyph sheet `{}` for `{}`",
                                source.display(),
                                dest.display()
                            ),
                        ),
                    );
                    return;
                }
            }
        } else {
            None
        };
        let blank_size = if source_missing && blank_if_source_missing {
            self.nodes.get(dest).and_then(|node| {
                let width = u32::try_from(self.query_layer_size(&node.layer, true).ok()?).ok()?;
                let height = u32::try_from(self.query_layer_size(&node.layer, false).ok()?).ok()?;
                (width > 0 && height > 0).then_some(SizeU32 { width, height })
            })
        } else {
            None
        };
        let frozen = if texture_copy {
            None
        } else if source_missing {
            blank_size.and_then(|size| {
                crate::FrozenFill::new(size, [0; 4]).map(crate::FrozenSurface::Fill)
            })
        } else if source_is_group {
            self.freeze_composite(source, region)
        } else {
            sheet
                .or_else(|| self.layer_surface(source))
                .or_else(|| self.freeze_cold_copy_input(source))
                .and_then(|surface| {
                    let (display, _) = snapshot_region_display(surface.size(), region)?;
                    Some(surface.copy_region(region, display))
                })
        };
        if !self.nodes.contains_key(dest) {
            self.create_image(dest, TextureRef::None, None);
        }
        if self.nodes.get(dest).is_some_and(|n| n.layer.is_group()) {
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::COPY_UNSUPPORTED,
                    "copy target is a layer group: copy-to-composite-texture semantics are not evidenced",
                ),
            );
            return;
        }

        let copy_id = CopyId(self.next_copy());
        let seq = self.next_texture_seq();
        if !texture_copy {
            self.reclaim_glyph_chain(dest);
            if let Some(surface) = frozen {
                #[cfg(feature = "capture-probe")]
                if let Some((watched, slot)) = self.screen_probe.get_mut() {
                    if watched == dest && slot.is_none() {
                        *slot = Some(surface.clone());
                    }
                }
                self.glyph_chains.remove(dest);
                self.prune_rebound_image_ops(dest, false);
                self.frozen_pixels.insert(
                    copy_id,
                    FrozenVersion {
                        owner: dest.clone(),
                        surface,
                        tinted_glyph: false,
                    },
                );
                self.bind_copy(kind, source, dest, copy_id, OpStatus::Executable);
                if self.copy_dest_counts.contains_key(dest) {
                    self.prune_copy_log(|op| &op.dest == dest);
                }
                return;
            }
            if let Some(mut chain) = self.glyph_cell_candidate(source, dest, x, y, x2, y2) {
                chain.copy_id = Some(copy_id);
                self.glyph_chains.insert(dest.clone(), chain);
            } else {
                self.glyph_chains.remove(dest);
            }
        }

        let screen_snapshot = if !texture_copy && source_is_screen {
            self.capture_screen_snapshot()
        } else {
            None
        };
        let source_texture = if source_is_group {
            None
        } else if source_missing {
            Some(TextureRef::None)
        } else {
            self.nodes
                .get(source)
                .map(|n| n.layer.texture.clone())
                .filter(|t| !matches!(t, TextureRef::None))
        };

        let texts = if source_is_group {
            Vec::new()
        } else {
            self.text_draws
                .get(source)
                .map(|t| t.draws.iter().cloned().collect())
                .unwrap_or_default()
        };
        if !texture_copy {
            self.prune_rebound_image_ops(dest, false);
        }

        let status = match kind {
            CopyKind::Copy | CopyKind::Copy2 => OpStatus::Executable,
            CopyKind::TexCopy => OpStatus::Unimplemented("gfx.copy.texcopy.unsupported"),
            CopyKind::TexSsCopy => OpStatus::Unimplemented("gfx.copy.texsscopy.unsupported"),
        };

        let dest_texture_before = self.nodes.get(dest).map(|n| n.layer.texture.clone());

        self.push_copy_log(CopyOp {
            seq,
            id: copy_id,
            kind,
            source: if source_is_screen {
                CopySource::Screen(source.clone())
            } else if source_is_group {
                CopySource::Group(source.clone())
            } else {
                CopySource::Layer(source.clone())
            },
            source_texture,
            dest_texture_before,
            blank_if_source_missing,
            texts,
            dest: dest.clone(),
            region,
            timing: CopyTiming::CommandCurrent,
            status,
        });
        if texture_copy {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::COPY_UNSUPPORTED,
                    match kind {
                        CopyKind::TexCopy => {
                            "TEXCOPY = official PASTESPRITE (FUN_0043ccd8→FUN_0040af1c,\
                             multi-part/tile paste); pixels not evidenced ⇒ the target layer keeps its texture and keeps drawing"
                        }
                        _ => {
                            "TEXSSCOPY = official GETSS (FUN_0043cd6c, capturing the current surface);\
                             pixels not evidenced ⇒ the target layer keeps its texture and keeps drawing"
                        }
                    },
                ),
            );
            return;
        }
        if let Some(snapshot) = screen_snapshot {
            self.last_screen_capture =
                Some((snapshot.contract_key, std::sync::Arc::clone(&snapshot)));
            self.screen_snapshots.insert(copy_id, snapshot);
            self.snapshot_layers_rev = self.snapshot_layers_rev.wrapping_add(1);
        }
        let mut snap_size = None;
        let mut snap_file = None;
        let mut snap_source = None;
        if source_is_group {
            snap_size = self
                .nodes
                .get(source)
                .map(|n| self.set_canvas_size(source, &n.layer));
        } else if let Some(src_node) = self.nodes.get(source) {
            snap_size = match &src_node.layer.texture {
                TextureRef::Asset(key) => {
                    snap_file = Some(key.clone());
                    self.asset_sizes.get(key).copied()
                }
                TextureRef::Snapshot(id) => {
                    snap_source = Some(*id);
                    self.snapshot_display_size(*id)
                }
                TextureRef::Offscreen(id) => self.nodes.get(id).and_then(|n| n.layer.group_size()),
                TextureRef::Movie { asset, .. } => self.movie_metas.get(asset).map(|m| SizeU32 {
                    width: m.width,
                    height: m.height,
                }),
                TextureRef::None | TextureRef::SolidBlack1x1 => {
                    src_node.layer.image_size().or_else(|| {
                        matches!(src_node.layer.texture, TextureRef::SolidBlack1x1).then_some(
                            SizeU32 {
                                width: 1,
                                height: 1,
                            },
                        )
                    })
                }
            };
        }

        if source_missing && blank_if_source_missing {
            snap_size = blank_size;
        }

        let mut snap_origin = None;
        if let Some(size) = snap_size {
            match snapshot_region_display(size, region) {
                Some((display, origin)) => {
                    snap_size = Some(display);
                    snap_origin = origin;
                }

                None => snap_size = None,
            }
        }
        if let Some(size) = snap_size {
            self.snapshot_sizes.insert(copy_id, size);
        }
        if let Some(origin) = snap_origin {
            self.snapshot_origins.insert(copy_id, origin);
        }

        self.snapshot_regions.insert(copy_id, region);
        if let Some(source) = snap_source {
            self.snapshot_sources.insert(copy_id, source);
        }
        if let Some(file) = snap_file {
            self.snapshot_files.insert(copy_id, file);
        }
        self.bind_copy(kind, source, dest, copy_id, status);
        self.prune_replaced_copy(dest, copy_id);
    }

    fn bind_copy(
        &mut self,
        kind: CopyKind,
        source: &LayerId,
        dest: &LayerId,
        copy_id: CopyId,
        status: OpStatus,
    ) {
        if kind == CopyKind::Copy && source != dest {
            let attrs = Arc::clone(&self.nodes[source].layer);
            if let Some(node) = self.nodes.get_mut(dest) {
                copy_attributes(&attrs, Arc::make_mut(&mut node.layer));
            }
        }
        if status == OpStatus::Executable && dest != source {
            self.clear_layer_texts(dest);
        }

        let copied_flag = (!matches!(kind, CopyKind::TexCopy | CopyKind::TexSsCopy))
            .then(|| self.nodes.get(source).is_some_and(|n| n.layer.alpha_aware));
        if let Some(node) = self.nodes.get_mut(dest) {
            let layer = Arc::make_mut(&mut node.layer);
            layer.texture = TextureRef::Snapshot(copy_id);
            if let Some(flag) = copied_flag {
                layer.alpha_aware = flag;
            }

            layer.kind = LayerKind::Image { size: None };
            layer.display_rect = Some(copy_id);
            layer.fill = None;
            layer.set_texture_status(match status {
                OpStatus::Executable => LayerStatus::Executable,
                OpStatus::Unimplemented(why) => LayerStatus::Unimplemented(why),
            });
        }
        self.invalidate_order(dest);
        if status != OpStatus::Executable {
            let why = match status {
                OpStatus::Unimplemented(why) => why,
                OpStatus::Executable => unreachable!(),
            };
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::COPY_UNSUPPORTED,
                    format!("{} not executed: {why}", kind.name()),
                ),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn cgact_transition(
        &mut self,
        from: &LayerId,
        to: Option<LayerId>,
        dst: Option<LayerId>,

        mask: Option<LayerId>,
        blend: i64,

        blend2: Option<i64>,
        x: Option<f64>,
        y: Option<f64>,

        is_t2: bool,
    ) {
        let action = if is_t2 {
            ImageAction::Other("transition2")
        } else {
            ImageAction::Other("transition")
        };
        let label = if is_t2 { "TRANSITION2" } else { "TRANSITION" };
        let dst_slot = if is_t2 { "ID4" } else { "ID3" };
        let Some(to) = to else {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::ARG_MISSING,
                    format!("{label} missing ID2 (the second source)"),
                ),
            );
            return;
        };
        let Some(dst) = dst else {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::ARG_MISSING,
                    format!("{label} missing {dst_slot} (the output layer)"),
                ),
            );
            return;
        };
        if is_t2 && mask.is_none() {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::ARG_MISSING,
                    "TRANSITION2 missing ID3 (the mask); no downgrade to TRANSITION",
                ),
            );
            return;
        }

        let sources = {
            let mut sources = vec![from, &to];
            if let Some(mask) = &mask {
                sources.push(mask);
            }
            sources
        };
        for id in &sources {
            if !self.nodes.contains_key(*id) {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!("{label} source `{}` does not exist", id.display()),
                    ),
                );
                return;
            }
        }
        if !self.nodes.contains_key(&dst) {
            self.create_image(&dst, TextureRef::None, None);
        }
        if self.nodes.get(&dst).is_some_and(|n| n.layer.is_group()) {
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::IMAGEOP_UNSUPPORTED,
                    format!("{label} output is a layer group: write-to-composite-texture semantics are not evidenced"),
                ),
            );
            return;
        }

        for id in &sources {
            let ok = self.nodes.get(*id).is_some_and(|n| {
                !n.layer.is_group()
                    && matches!(
                        n.layer.texture,
                        TextureRef::Asset(_)
                            | TextureRef::Snapshot(_)
                            | TextureRef::SolidBlack1x1
                            | TextureRef::Movie { .. }
                    )
                    && n.layer.texture_status == LayerStatus::Executable
                    && match &n.layer.texture {
                        TextureRef::Snapshot(sid) => self.snapshot_materializable(*sid, 8),
                        _ => true,
                    }
            });
            if !ok {
                let why = "gfx.imageop.copy_source.unsupported";
                if let Some(node) = self.nodes.get_mut(*id) {
                    Arc::make_mut(&mut node.layer)
                        .set_texture_status(LayerStatus::Unimplemented(why));
                }
                self.push_diag(
                    "CGACT",
                    error::unimplemented(
                        error::code::IMAGEOP_UNSUPPORTED,
                        format!(
                            "{label} source `{}` pixels cannot be resolved: {why}",
                            id.display()
                        ),
                    ),
                );
                return;
            }
        }
        let seq = self.next_texture_seq();
        let target_base = self.image_target_base(&dst);
        let (texts, texts_signature) = if from != &dst {
            self.source_text_snapshot(from)
        } else {
            (Vec::new(), 0)
        };

        self.push_image_log(ImageOp {
            seq,
            source: from.clone(),
            source2: Some(to.clone()),
            source3: mask.clone(),
            source_texture: None,
            target_base,
            target: Some(dst.clone()),
            texts,
            texts_signature,
            action,
            set: Some(EngineValue::Int(blend.clamp(0, 256))),
            set2: blend2.map(|v| EngineValue::Int(v.clamp(0, 256))),
            set_str: None,
            sx: None,
            sy: None,
            x,
            y,
            x2: None,
            y2: None,
            region_from_fixed: false,
            alpha_aware: false,

            source_alpha: 256,
            target_alpha: 256,
            resize_base: None,
            status: OpStatus::Executable,
        });
    }

    fn cgact_swap(&mut self, source: &LayerId, dest: &LayerId, image_only: bool) {
        if !self.nodes.contains_key(source) || !self.nodes.contains_key(dest) {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::LAYER_MISSING,
                    format!(
                        "SWAP source/target does not exist: `{}` / `{}`",
                        source.display(),
                        dest.display()
                    ),
                ),
            );
            return;
        }
        if self.nodes[source].layer.is_group() || self.nodes[dest].layer.is_group() {
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::COPY_UNSUPPORTED,
                    "layer-group SWAP is not evidenced (image layers only)",
                ),
            );
            return;
        }

        let src = Arc::clone(&self.nodes[source].layer);
        let dst = Arc::clone(&self.nodes[dest].layer);
        {
            let Some(s) = self.nodes.get_mut(source) else {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!(
                            "the SWAP source vanished during the swap: `{}`",
                            source.display()
                        ),
                    ),
                );
                return;
            };
            let layer = Arc::make_mut(&mut s.layer);
            layer.texture = dst.texture.clone();
            layer.fill = dst.fill;
            layer.texture_status = dst.texture_status;
            layer.alpha_aware = dst.alpha_aware;
            layer.transform.x = dst.transform.x;
            layer.transform.y = dst.transform.y;
            layer.refresh_status();
        }
        {
            let Some(d) = self.nodes.get_mut(dest) else {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!(
                            "the SWAP target vanished during the swap: `{}`",
                            dest.display()
                        ),
                    ),
                );
                return;
            };
            let layer = Arc::make_mut(&mut d.layer);
            layer.texture = src.texture.clone();
            layer.fill = src.fill;
            layer.texture_status = src.texture_status;
            layer.alpha_aware = src.alpha_aware;
            layer.transform.x = src.transform.x;
            layer.transform.y = src.transform.y;
            layer.refresh_status();
        }
        if !image_only {
            let swap_attrs = |a: &mut Layer, b: &Layer| {
                a.kind = b.kind.clone();
                a.display_rect = b.display_rect;
                a.visible = b.visible;
                a.alpha = b.alpha;
                a.blend = b.blend;
                a.transition = b.transition.clone();
            };
            let Some(s) = self.nodes.get_mut(source) else {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!(
                            "the SWAP source vanished during the attribute swap: `{}`",
                            source.display()
                        ),
                    ),
                );
                return;
            };
            swap_attrs(Arc::make_mut(&mut s.layer), &dst);
            let Some(d) = self.nodes.get_mut(dest) else {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!(
                            "the SWAP target vanished during the attribute swap: `{}`",
                            dest.display()
                        ),
                    ),
                );
                return;
            };
            swap_attrs(Arc::make_mut(&mut d.layer), &src);

            self.invalidate_order(source);
            self.invalidate_order(dest);
        }

        for (texture, owner) in [(&src.texture, dest), (&dst.texture, source)] {
            if let TextureRef::Snapshot(id) = texture {
                if let Some(version) = self.frozen_pixels.get_mut(id) {
                    version.owner = owner.clone();
                }
            }
        }
        let src_texts = self.text_draws.remove(source);
        let dst_texts = self.text_draws.remove(dest);
        let texts_changed = src_texts.is_some() || dst_texts.is_some();
        if let Some(mut t) = src_texts {
            for d in &mut t.draws {
                d.target = dest.clone();
            }
            self.text_revision_seq = self.text_revision_seq.wrapping_add(1);
            t.revision = self.text_revision_seq;
            self.text_draws.insert(dest.clone(), t);
        }
        if let Some(mut t) = dst_texts {
            for d in &mut t.draws {
                d.target = source.clone();
            }
            self.text_revision_seq = self.text_revision_seq.wrapping_add(1);
            t.revision = self.text_revision_seq;
            self.text_draws.insert(source.clone(), t);
        }
        if texts_changed {
            self.bump_text_draws();
        }
    }

    fn cgact_text(
        &mut self,
        target: &LayerId,
        set: Option<EngineValue>,
        set_str: Option<Vec<u8>>,
        x: Option<f64>,
        y: Option<f64>,
        bno: Option<i64>,
    ) {
        if !self.nodes.contains_key(target) {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::LAYER_MISSING,
                    format!(
                        "CGACT[TEXT] target layer `{}` does not exist",
                        target.display()
                    ),
                ),
            );
            return;
        }
        if self.nodes.get(target).is_some_and(|n| n.layer.is_group()) {
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::IMAGEOP_UNSUPPORTED,
                    "CGACT[TEXT] target is a layer group: write-to-composite-texture semantics are not evidenced",
                ),
            );
            return;
        }

        let bytes = match set_str {
            Some(b) if !b.is_empty() => b,
            other => {
                let detail = if other.is_some() {
                    "CGACT[TEXT] SETSTR is an empty string: official draws nothing (the normal path when es_Text advances to a NUL or missing name)"
                } else {
                    "CGACT[TEXT] without SETSTR: official treats it as the argument table's empty-string default (draws nothing)"
                };
                self.push_diag("CGACT", error::verbose(error::code::TEXT_EMPTY, detail));
                return;
            }
        };

        let set = set.as_ref().and_then(EngineValue::as_int).unwrap_or(0);

        let codec = self.payload_codec(&bytes);
        let draw = TextDraw {
            target: target.clone(),
            bytes,
            codec,

            x: x.map(|v| v.round() as i64).unwrap_or(0),
            y: y.map(|v| v.round() as i64).unwrap_or(0),

            style: self.style.clone(),
            set,
            bno,
            image: None,
        };
        if self.paint_plain_text(target, &draw) {
            return;
        }
        self.push_text_draw(target, draw);
    }

    fn paint_plain_text(&mut self, target: &LayerId, draw: &TextDraw) -> bool {
        if self.text_rasterizer.is_none()
            || draw.set != 0
            || draw.style.draw_mode != 0
            || draw.style.rotation != 0
            || draw.style.stroke.is_some()
            || draw
                .style
                .color2
                .is_some_and(|color| color != draw.style.color)
            || (self.text_surface.layer.as_ref() == Some(target)
                && !self.text_surface.glyphs.is_empty())
        {
            return false;
        }
        let Some(paint) = self
            .text_rasterizer
            .as_mut()
            .and_then(|rasterize| rasterize(draw))
        else {
            return false;
        };
        self.draw_pixels(target, paint.as_ref())
    }

    fn draw_pixels(&mut self, target: &LayerId, paint: &PixelPaint<'_>) -> bool {
        if !self.update_surface(target, None, SurfaceEdit::Draw(paint)) {
            return false;
        }
        self.glyph_chains.remove(target);
        self.next_texture_seq();
        true
    }

    fn push_text_draw(&mut self, target: &LayerId, draw: TextDraw) {
        let (dropped, changed) = {
            let texts = self.text_draws.entry(target.clone()).or_default();
            let before = texts.dropped;
            let changed = texts.push(draw);
            (texts.dropped - before, changed)
        };
        if changed {
            self.text_revision_seq = self.text_revision_seq.wrapping_add(1);
            let seq = self.text_revision_seq;
            if let Some(texts) = self.text_draws.get_mut(target) {
                texts.revision = seq;
            }
            self.bump_text_draws();
        }
        if dropped > 0 {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::TEXT_UNSUPPORTED,
                    format!(
                        "text draws for one layer hit the {MAX_TEXT_DRAWS_PER_LAYER} cap; dropped the oldest {dropped}",
                    ),
                ),
            );
        }
    }

    fn reclaim_glyph_chain(&mut self, dest: &LayerId) {
        let Some(chain) = self.glyph_chains.get(dest) else {
            return;
        };
        if !chain.merged {
            return;
        }
        let Some(copy_id) = chain.copy_id else {
            return;
        };
        let meido_seq = chain.meido_seq;
        let snap = TextureRef::Snapshot(copy_id);

        if let Some(seqs) = self.snapshot_reads.get(&copy_id) {
            if seqs.iter().any(|(seq, _)| Some(*seq) != meido_seq) {
                return;
            }
        }
        for (id, node) in &self.nodes {
            if id != dest && node.layer.texture == snap {
                return;
            }
        }
        for snapshot in self.screen_snapshots.values() {
            if snapshot.snapshot_textures.contains(&copy_id) {
                return;
            }
        }

        if let Ok(pos) = self.copy_log.binary_search_by_key(&copy_id, |c| c.id) {
            let removed = self.copy_log.remove(pos);
            self.index_forget_copy(&removed);
        }
        if let Some(seq) = meido_seq {
            if let Ok(pos) = self.image_log.binary_search_by_key(&seq, |op| op.seq) {
                let removed = self.image_log.remove(pos);
                self.index_forget_image(&removed);
            }
        }

        self.release_copy_metadata(copy_id);
    }

    fn release_copy_metadata(&mut self, copy_id: CopyId) {
        self.baked_copies.borrow_mut().remove(&copy_id);
        self.snapshot_sizes.remove(&copy_id);
        self.snapshot_origins.remove(&copy_id);
        self.snapshot_regions.remove(&copy_id);
        self.snapshot_files.remove(&copy_id);
        self.snapshot_sources.remove(&copy_id);
    }

    fn freeze_glyph_input(
        &self,
        source: &LayerId,
        region: CopyRegion,
    ) -> Result<Option<crate::FrozenSurface>, ()> {
        let Some(layer) = self.layer(source) else {
            return Ok(None);
        };
        if self.surface_has_pending_draws(source) {
            return Ok(None);
        }
        let TextureRef::Asset(key) = &layer.texture else {
            return Ok(self.layer_surface(source));
        };
        if let Some(asset) = self.resident_assets.freeze(key) {
            return Ok(Some(crate::FrozenSurface::Asset(asset)));
        }
        let Some(load) = self.glyph_loader.as_ref() else {
            return Ok(None);
        };
        if region == CopyRegion::Full
            && self
                .asset_size(key)
                .is_some_and(|s| s.width > 512 || s.height > 512)
        {
            return Ok(None);
        }
        let pixels = load(key).ok_or(())?;
        let asset =
            crate::FrozenAsset::from_pixels(std::rc::Rc::from(key.as_slice()), pixels).ok_or(())?;
        Ok(Some(crate::FrozenSurface::Asset(asset)))
    }

    fn freeze_cold_copy_input(&self, source: &LayerId) -> Option<crate::FrozenSurface> {
        let layer = self.layer(source)?;
        let TextureRef::Asset(key) = &layer.texture else {
            return None;
        };
        if self
            .asset_size(key)
            .or_else(|| layer.image_size())
            .is_some_and(|size| {
                u64::from(size.width) * u64::from(size.height) > 128 * 1024 * 1024 / 4
            })
        {
            return None;
        }
        let pixels = self.glyph_loader.as_ref()?(key)?;
        crate::FrozenAsset::from_pixels(std::rc::Rc::from(key.as_slice()), pixels)
            .map(crate::FrozenSurface::Asset)
    }

    fn glyph_cell_candidate(
        &self,
        source: &LayerId,
        dest: &LayerId,
        x: Option<f64>,
        y: Option<f64>,
        x2: Option<f64>,
        y2: Option<f64>,
    ) -> Option<GlyphChain> {
        if source == dest {
            return None;
        }

        if self
            .text_draws
            .get(source)
            .is_some_and(|texts| !texts.draws.is_empty())
        {
            return None;
        }
        let region = match (x, y, x2, y2) {
            (None, None, None, None) => None,
            (Some(x), Some(y), Some(x2), Some(y2)) => {
                let (cx, cy) = (x.round() as i64, y.round() as i64);
                let (cw, ch) = (x2.round() as i64 - cx + 1, y2.round() as i64 - cy + 1);
                if cx < 0 || cy < 0 || !(1..=512).contains(&cw) || !(1..=512).contains(&ch) {
                    return None;
                }
                Some((cx as u32, cy as u32, cw as u32, ch as u32))
            }
            _ => return None,
        };

        let (asset, snapshot_cell, snapshot_size) =
            match self.nodes.get(source).map(|n| &n.layer.texture) {
                Some(TextureRef::Asset(key)) => (key.clone(), None, None),
                Some(TextureRef::Snapshot(parent)) if region.is_none() => {
                    let key = self.snapshot_files.get(parent)?.clone();
                    let size = self.snapshot_display_size(*parent)?;
                    let (ox, oy) = self.snapshot_origins.get(parent).copied().unwrap_or((0, 0));
                    if ox < 0 || oy < 0 || size.width == 0 || size.height == 0 {
                        return None;
                    }
                    (
                        key,
                        Some((ox as u32, oy as u32, size.width, size.height)),
                        Some(size),
                    )
                }
                _ => return None,
            };
        let dest_node = self.nodes.get(dest)?;
        if dest_node.layer.is_group() {
            return None;
        }

        let known = self.glyph_chains.contains_key(dest);
        let empty = known
            || matches!(
                dest_node.layer.texture,
                TextureRef::SolidBlack1x1 | TextureRef::None
            );
        if !empty {
            return None;
        }

        if let Some(cell) = region {
            return Some(GlyphChain {
                asset,
                cell: Some(cell),
                width: cell.2,
                height: cell.3,
                tint: None,
                copy_id: None,
                meido_seq: None,
                merged: false,
            });
        }

        if let (Some(cell), Some(size)) = (snapshot_cell, snapshot_size) {
            return Some(GlyphChain {
                asset,
                cell: Some(cell),
                width: size.width,
                height: size.height,
                tint: None,
                copy_id: None,
                meido_seq: None,
                merged: false,
            });
        }
        let size = self.asset_sizes.get(&asset).copied()?;
        if size.width == 0 || size.height == 0 || size.width > 512 || size.height > 512 {
            return None;
        }
        Some(GlyphChain {
            asset,
            cell: None,
            width: size.width,
            height: size.height,
            tint: None,
            copy_id: None,
            meido_seq: None,
            merged: false,
        })
    }

    fn derive_chain_from_layer_asset(&self, source: &LayerId) -> Option<GlyphChain> {
        let node = self.nodes.get(source)?;
        if node.layer.is_group() {
            return None;
        }
        let TextureRef::Asset(key) = &node.layer.texture else {
            return None;
        };
        let tail = self.layer_tail.get(source);
        if tail.is_some_and(|tail| tail.last_non_meido_seq > 0) {
            return None;
        }
        let (meido_seq, tint) = match tail.and_then(|tail| tail.last_meido) {
            Some((seq, tint)) => (Some(seq), tint),

            None => return None,
        };
        Some(GlyphChain {
            asset: key.clone(),
            cell: None,

            width: 0,
            height: 0,
            tint,
            copy_id: None,
            meido_seq,
            merged: false,
        })
    }

    fn lookup_copy(&self, id: CopyId) -> Option<&CopyOp> {
        let index = self.copy_log.binary_search_by_key(&id, |c| c.id).ok()?;
        self.copy_log.get(index)
    }

    fn derive_chain_from_copy(&self, dest: &LayerId) -> Result<GlyphChain, &'static str> {
        let node = self.nodes.get(dest).ok_or("dest missing")?;
        if node.layer.is_group() {
            return Err("dest is group");
        }
        let TextureRef::Snapshot(copy_id) = node.layer.texture else {
            return Err("dest texture not snapshot");
        };
        let copy = self.lookup_copy(copy_id).ok_or("producer missing")?;
        if copy.status != OpStatus::Executable {
            return Err("copy not executable");
        }
        if &copy.dest != dest {
            return Err("copy dest mismatch");
        }
        if !matches!(copy.kind, CopyKind::Copy | CopyKind::Copy2) {
            return Err("copy kind");
        }
        if !copy.texts.is_empty() {
            return Err("copy froze texts");
        }
        if !matches!(copy.source, CopySource::Layer(_)) {
            return Err("copy source not layer");
        }
        if self
            .layer_tail
            .get(dest)
            .is_some_and(|tail| tail.last_non_meido_seq > copy.seq)
        {
            return Err("later non-meido write");
        }

        let (asset, cell, width, height) = match (copy.source_texture.as_ref(), &copy.region) {
            (Some(TextureRef::Asset(key)), CopyRegion::Full) => {
                let size = self
                    .snapshot_sizes
                    .get(&copy_id)
                    .copied()
                    .or_else(|| self.asset_sizes.get(key).copied());
                match size {
                    Some(size) => (key.clone(), None, size.width, size.height),
                    None => (key.clone(), None, 0, 0),
                }
            }
            (Some(TextureRef::Asset(key)), CopyRegion::Partial { x, y, x2, y2 }) => {
                let (cx, cy) = (x.unwrap_or(0), y.unwrap_or(0));
                let (cx2, cy2) = (x2.unwrap_or(cx), y2.unwrap_or(cy));
                if cx < 0 || cy < 0 || cx2 < cx || cy2 < cy {
                    return Err("region invalid");
                }
                let (cw, ch) = ((cx2 - cx + 1) as u32, (cy2 - cy + 1) as u32);
                if cw == 0 || ch == 0 || cw > 4096 || ch > 4096 {
                    return Err("region out of range");
                }
                (key.clone(), Some((cx as u32, cy as u32, cw, ch)), cw, ch)
            }
            (Some(TextureRef::Snapshot(parent)), CopyRegion::Full) => {
                let key = self
                    .snapshot_files
                    .get(parent)
                    .ok_or("snapshot source not a single asset")?
                    .clone();
                let size = self
                    .snapshot_display_size(*parent)
                    .ok_or("snapshot size unknown")?;
                let (ox, oy) = self.snapshot_origins.get(parent).copied().unwrap_or((0, 0));
                if ox < 0 || oy < 0 || size.width == 0 || size.height == 0 {
                    return Err("snapshot region invalid");
                }
                (
                    key,
                    Some((ox as u32, oy as u32, size.width, size.height)),
                    size.width,
                    size.height,
                )
            }
            (Some(TextureRef::Snapshot(_)), _) => return Err("snapshot source with region"),
            _ => return Err("source texture not asset"),
        };

        if cell.is_some() && (width == 0 || height == 0) {
            return Err("zero size");
        }
        let (meido_seq, tint) = match self.layer_tail.get(dest).and_then(|tail| tail.last_meido) {
            Some((seq, tint)) if seq > copy.seq => (Some(seq), tint),
            _ => (None, None),
        };
        Ok(GlyphChain {
            asset,
            cell,
            width,
            height,
            tint,
            copy_id: Some(copy_id),
            meido_seq,
            merged: false,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn lower_glyph_chain(
        &mut self,
        action: &ImageAction,
        source: &LayerId,
        target: Option<&LayerId>,
        explicit_target: bool,
        set: Option<&EngineValue>,
        sx: Option<f64>,
        sy: Option<f64>,
        x: Option<f64>,
        y: Option<f64>,
    ) -> bool {
        if action.is_scale() {
            if let (false, Some((w, h))) = (explicit_target, sx.zip(sy)) {
                if let Some(chain) = self.glyph_chains.get_mut(source) {
                    if w > 0.0 && h > 0.0 && w <= 4096.0 && h <= 4096.0 {
                        chain.width = w.round() as u32;
                        chain.height = h.round() as u32;
                        return true;
                    }
                }
            }
            let Some(t) = target else { return false };

            let Some((w, h)) = sx.zip(sy) else {
                return false;
            };

            if !(w > 0.0 && h > 0.0 && w <= 4096.0 && h <= 4096.0) {
                return false;
            }
            let Some(src) = self.nodes.get(source) else {
                return false;
            };
            let TextureRef::Asset(asset) = &src.layer.texture else {
                return false;
            };
            let empty = self.nodes.get(t).is_some_and(|n| {
                matches!(
                    n.layer.texture,
                    TextureRef::SolidBlack1x1 | TextureRef::None
                )
            });
            if !empty {
                return false;
            }
            self.glyph_chains.insert(
                t.clone(),
                GlyphChain {
                    asset: asset.clone(),
                    cell: None,
                    width: w.round() as u32,
                    height: h.round() as u32,
                    tint: None,
                    copy_id: None,
                    meido_seq: None,
                    merged: false,
                },
            );

            return false;
        }
        if action.is_meido() {
            let t = target.unwrap_or(source);
            if let Some(chain) = self.glyph_chains.get_mut(t) {
                chain.tint = set
                    .and_then(EngineValue::as_int)
                    .map(|v| (v as u32) & 0x00ff_ffff);
            }
            return false;
        }
        if matches!(action, ImageAction::Merge | ImageAction::Merge2) {
            let Some(t) = target else { return false };

            if t == source || !self.nodes.contains_key(t) {
                return false;
            }

            if let Some(TextureRef::Snapshot(id)) = self.layer(source).map(|l| &l.texture) {
                if self.frozen_pixels.get(id).is_some_and(|v| v.tinted_glyph) {
                    if self.layer(source).is_none_or(|l| l.alpha < 256)
                        || self.layer(t).is_none_or(|l| l.alpha < 256)
                    {
                        return false;
                    }
                    let Some(crate::FrozenSurface::Asset(asset)) = self.layer_surface(source)
                    else {
                        return false;
                    };
                    let glyph = crate::surface::glyph::ImageGlyph::from_tinted(asset.pixels());
                    let (x, y) = (
                        x.unwrap_or_default().round() as i64,
                        y.unwrap_or_default().round() as i64,
                    );
                    return self.draw_pixels(t, &glyph.at(x, y));
                }
            }
            if !self.glyph_chains.contains_key(source) {
                if let Some(chain) = self.derive_chain_from_layer_asset(source) {
                    self.glyph_chains.insert(source.clone(), chain);
                } else if matches!(
                    self.nodes.get(source).map(|n| &n.layer.texture),
                    Some(TextureRef::Snapshot(id)) if self.frozen_surface(*id).is_none()
                ) {
                    match self.derive_chain_from_copy(source) {
                        Ok(chain) => {
                            self.glyph_chains.insert(source.clone(), chain);
                        }
                        Err(reason) => {
                            if self.chain_diag_budget > 0 {
                                self.chain_diag_budget -= 1;
                                self.push_diag(
                                    "CGACT",
                                    error::recoverable(
                                        error::code::PERF,
                                        format!(
                                            "glyph chain derivation missed `{}`: {reason}",
                                            source.display()
                                        ),
                                    ),
                                );
                            }
                        }
                    }
                }
            }
            let Some(chain) = self.glyph_chains.get(source).cloned() else {
                return false;
            };

            let src_alpha = self.nodes.get(source).map(|n| n.layer.alpha).unwrap_or(256);
            let dst_alpha = self.nodes.get(t).map(|n| n.layer.alpha).unwrap_or(256);
            if src_alpha < 256 || dst_alpha < 256 {
                return false;
            }
            let draw = TextDraw {
                target: t.clone(),
                bytes: Vec::new(),
                codec: self.current_text_codec(),
                x: x.map(|v| v.round() as i64).unwrap_or(0),
                y: y.map(|v| v.round() as i64).unwrap_or(0),
                style: self.style.clone(),
                set: 0,
                bno: None,
                image: Some(crate::text::TextImage {
                    asset: chain.asset,
                    cell: chain.cell,
                    width: chain.width,
                    height: chain.height,
                    tint: chain.tint,
                }),
            };
            if glyph_trace() {
                if let Some(image) = &draw.image {
                    self.push_diag(
                        "CGACT",
                        error::verbose(
                            error::code::TEXT_IMAGE_GLYPH,
                            format!(
                                "external glyph chain fallback: {} -> {} asset={} cell={:?} {}x{} tint={:?} at ({},{})",
                                source.display(),
                                t.display(),
                                String::from_utf8_lossy(&image.asset),
                                image.cell,
                                image.width,
                                image.height,
                                image.tint,
                                draw.x,
                                draw.y
                            ),
                        ),
                    );
                }
            }
            let painted = draw.image.as_ref().is_some_and(|image| {
                let Some(asset) = self.resident_assets.freeze(&image.asset) else {
                    return false;
                };
                let Some(glyph) = crate::surface::glyph::ImageGlyph::new(image, asset.pixels())
                else {
                    return false;
                };
                let paint = glyph.at(draw.x, draw.y);
                self.draw_pixels(t, &paint)
            });
            if !painted {
                self.push_text_draw(t, draw);
            }

            if let Some(chain) = self.glyph_chains.get_mut(source) {
                chain.merged = true;
            }
            return true;
        }

        if let Some(t) = target {
            self.glyph_chains.remove(t);
        } else {
            self.glyph_chains.remove(source);
        }
        false
    }

    fn image_target_base(&self, target: &LayerId) -> Option<ImageTargetBase> {
        self.nodes.get(target).map(|n| ImageTargetBase {
            texture: n.layer.texture.clone(),
            fill: n.layer.fill,
            size: n.layer.image_size(),
        })
    }

    fn source_text_snapshot(&self, source: &LayerId) -> (Vec<TextDraw>, u64) {
        let Some(texts) = self.text_draws.get(source) else {
            return (Vec::new(), 0);
        };
        if texts.draws.is_empty() {
            return (Vec::new(), 0);
        }
        let mut signature = 0xcbf2_9ce4_8422_2325_u64;
        for draw in &texts.draws {
            signature ^= draw.fingerprint();
            signature = signature.wrapping_mul(0x100_0000_01b3);
        }
        (texts.draws.iter().cloned().collect(), signature)
    }

    fn set_scaled_size(&mut self, id: &LayerId, size: SizeU32) {
        if let Some(node) = self.nodes.get_mut(id) {
            let layer = Arc::make_mut(&mut node.layer);
            layer.kind = LayerKind::Image { size: Some(size) };
            layer.display_rect = None;
            self.invalidate_order(id);
        }
    }

    fn scale_identity(edit: &SurfaceEdit<'_>) -> Option<ScaleEdit> {
        match edit {
            SurfaceEdit::Scale(_, size, linear, region) => Some(ScaleEdit::Scale {
                size: *size,
                linear: *linear,
                region: *region,
            }),
            SurfaceEdit::ScaleHundredths(_, size, region) => Some(ScaleEdit::Hundredths {
                size: *size,
                region: *region,
            }),
            SurfaceEdit::Size4(_, size, region) => Some(ScaleEdit::Size4 {
                size: *size,
                region: *region,
            }),
            _ => None,
        }
    }

    fn update_surface(
        &mut self,
        target: &LayerId,
        flag: Option<bool>,
        edit: SurfaceEdit<'_>,
    ) -> bool {
        let Some(layer) = self.layer(target) else {
            return false;
        };
        if layer.texture_status != LayerStatus::Executable
            || self.image_target_counts.contains_key(target)
            || self.baked_images.borrow().contains_key(target)
        {
            return false;
        }
        let solid = matches!(layer.texture, TextureRef::SolidBlack1x1);
        let previous = match layer.texture {
            TextureRef::Snapshot(id) if self.frozen_surface(id).is_some() => Some(id),
            TextureRef::Snapshot(_) | TextureRef::Movie { .. } | TextureRef::Offscreen(_) => {
                return false;
            }
            _ => None,
        };
        let surface = match (previous, solid, &edit) {
            (_, _, SurfaceEdit::PageClear) => self
                .layer_surface_size(target)
                .and_then(|size| crate::FrozenFill::new(size, [0; 4]))
                .map(crate::FrozenSurface::Fill),
            (
                _,
                _,
                SurfaceEdit::Scale(input, ..)
                | SurfaceEdit::ScaleHundredths(input, ..)
                | SurfaceEdit::Size4(input, ..)
                | SurfaceEdit::Rotation(input, ..),
            ) => self.layer_surface(input),
            (_, _, SurfaceEdit::Meido(_)) => {
                match self.freeze_glyph_input(target, CopyRegion::Full) {
                    Ok(surface) => surface,
                    Err(()) if self.layer_surface(target).is_some() => {
                        return false;
                    }
                    Err(()) => {
                        self.push_diag(
                            "CGACT",
                            error::recoverable(
                                error::code::TEXTURE_MISSING,
                                format!("MEIDO could not freeze `{}`", target.display()),
                            ),
                        );
                        return true;
                    }
                }
            }
            (_, _, SurfaceEdit::Draw(_) | SurfaceEdit::Merge(..)) => {
                self.layer_surface_with(target, Some(&edit))
            }
            (_, _, SurfaceEdit::Mask(_)) => self.layer_surface(target),
            (Some(id), _, _) => self.frozen_surface(id).cloned(),
            (_, true, SurfaceEdit::Repaint(_, None)) => crate::FrozenFill::new(
                layer.image_size().unwrap_or(SizeU32 {
                    width: 1,
                    height: 1,
                }),
                layer.fill.unwrap_or_default(),
            )
            .map(crate::FrozenSurface::Fill),
            _ => self.layer_surface(target),
        };
        let Some(surface) = surface else {
            return false;
        };
        let rotation_source = match &edit {
            SurfaceEdit::Rotation(input, ..) => self.layer_surface(input),
            _ => None,
        };
        let canvas = surface.canvas();
        if matches!(edit, SurfaceEdit::Meido(_)) && !surface.can_tint_glyph() {
            return false;
        }
        if matches!(&edit, SurfaceEdit::Mask(mask) if mask.canvas() != canvas) {
            return false;
        }
        if u64::from(canvas.width) * u64::from(canvas.height) > 128 * 1024 * 1024 / 4
            || self.image_log.iter().any(|op| {
                op.source2.as_ref() == Some(target) || op.source3.as_ref() == Some(target)
            })
        {
            return false;
        }
        let cross_file = match edit {
            SurfaceEdit::Scale(input, ..) | SurfaceEdit::ScaleHundredths(input, ..)
                if input != target =>
            {
                Some(match &layer.texture {
                    TextureRef::Asset(key) => Some(std::rc::Rc::<[u8]>::from(key.as_slice())),
                    TextureRef::Snapshot(id) => self
                        .frozen_surface(*id)
                        .and_then(|s| s.source_file().cloned()),
                    _ => None,
                })
            }
            _ => None,
        };
        let tinted_glyph = match edit {
            SurfaceEdit::Meido(_) => true,
            SurfaceEdit::Scale(input, ..) if input == target => previous
                .and_then(|id| self.frozen_pixels.get(&id))
                .is_some_and(|version| version.tinted_glyph),
            _ => false,
        };

        let identity = Self::scale_identity(&edit)
            .filter(|_| matches!(surface, crate::FrozenSurface::Asset(_)))
            .map(|key| {
                let source = match &edit {
                    SurfaceEdit::Scale(input, ..)
                    | SurfaceEdit::ScaleHundredths(input, ..)
                    | SurfaceEdit::Size4(input, ..) => {
                        self.nodes.get(*input).map(|n| n.layer.texture.clone())
                    }
                    _ => None,
                };
                (key, source)
            })
            .and_then(|(key, source)| source.map(|source| (key, source)));
        if let Some((key, ref source)) = identity {
            let current = self.image_results.get(target);
            if current.is_some_and(|last| {
                last.edit == key
                    && last.source == *source
                    && matches!(self.nodes.get(target).map(|n| &n.layer.texture), Some(TextureRef::Snapshot(id)) if *id == last.result)
            }) {
                if let Some(value) = flag {
                    if let Some(node) = self.nodes.get_mut(target) {
                        Arc::make_mut(&mut node.layer).alpha_aware = value;
                    }
                }
                return true;
            }
        }
        if let Some(previous) = previous {
            let pinned = self.snapshot_reads.contains_key(&previous)
                || Self::indirect_readers(&self.screen_snapshots, &self.copy_log, &self.image_log)
                    .any(|id| id == previous);
            if !pinned {
                self.frozen_pixels.remove(&previous);
            }
        }
        let next = match edit {
            SurfaceEdit::PageClear => surface,
            SurfaceEdit::Meido(gain) => surface.tint_glyph(gain),
            SurfaceEdit::Draw(paint) => {
                surface.edit_pixels(|dst| paint(&mut dst.rgba, dst.width, dst.height))
            }
            SurfaceEdit::Rotation(_, degrees, reuse) => {
                let Some(source) = rotation_source else {
                    return false;
                };
                surface.rotated(&source, degrees, reuse)
            }
            SurfaceEdit::Scale(_, size, linear, region) => {
                let mut result = surface.scaled(size, linear, region, self.config.scale_profile);
                if let Some(file) = cross_file {
                    self.glyph_chains.remove(target);
                    result.set_source_file(file);
                }
                result
            }
            SurfaceEdit::ScaleHundredths(_, size, region) => {
                surface.scaled_hundredths(size, region, self.config.scale_profile)
            }
            SurfaceEdit::Size4(_, size, region) => {
                let Some(next) = surface.size4(size, region, self.config.scale_profile) else {
                    return false;
                };
                next
            }
            SurfaceEdit::Mask(mask) => surface.masked(mask),
            SurfaceEdit::Merge(upper, blend) => surface.merged(upper, blend),
            SurfaceEdit::Transform(transform) => surface.transform(transform),
            SurfaceEdit::Repaint(paint, region) => surface.repaint(paint, region),
        };
        if solid {
            if let crate::FrozenSurface::Fill(fill) = &next {
                if fill.canvas == fill.covered && fill.source_file.is_none() {
                    let layer = Arc::make_mut(
                        &mut self.nodes.get_mut(target).expect("surface target").layer,
                    );
                    layer.fill = Some(fill.rgba);
                    if let Some(value) = flag {
                        layer.alpha_aware = value;
                    }
                    self.clear_layer_texts(target);
                    return true;
                }
            }
        }
        let id = CopyId(self.next_copy());
        self.frozen_pixels.insert(
            id,
            FrozenVersion {
                owner: target.clone(),
                surface: next,
                tinted_glyph,
            },
        );
        let layer = Arc::make_mut(&mut self.nodes.get_mut(target).expect("surface target").layer);
        layer.texture = TextureRef::Snapshot(id);
        layer.fill = None;
        if previous.is_some() && layer.display_rect == previous {
            layer.display_rect = Some(id);
        }
        if let Some(value) = flag {
            layer.alpha_aware = value;
        }
        if let Some((edit, source)) = identity {
            self.image_results.insert(
                target.clone(),
                ImageResult {
                    edit,
                    source,
                    result: id,
                },
            );
        }
        self.clear_layer_texts(target);
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn cgact_image(
        &mut self,
        name: &str,
        action: ImageAction,
        source: &LayerId,
        target: Option<LayerId>,
        set: Option<EngineValue>,
        set2: Option<EngineValue>,
        set_str: Option<Vec<u8>>,
        sx: Option<f64>,
        sy: Option<f64>,
        x: Option<f64>,
        y: Option<f64>,
        x2: Option<f64>,
        y2: Option<f64>,
        region_from_fixed: bool,
    ) {
        if !self.nodes.contains_key(source) {
            let explicit_size = match (sx, sy) {
                (Some(w), Some(h)) if w > 0.0 && h > 0.0 => Some(SizeU32 {
                    width: w.round().max(1.0) as u32,
                    height: h.round().max(1.0) as u32,
                }),
                _ => None,
            };
            let self_only = matches!(
                action,
                ImageAction::Reverse | ImageAction::Horizontal | ImageAction::Vertical
            );
            let size_from_params = action.is_scale() && explicit_size.is_some();
            if size_from_params || self_only {
                self.create_image(source, TextureRef::SolidBlack1x1, explicit_size);
            }
            if !self.nodes.contains_key(source) {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!("image-op source `{}` does not exist", source.display()),
                    ),
                );
                return;
            }
        }

        let explicit_target = target.is_some();
        let target = target.or_else(|| Some(source.clone()));
        if let Some(t) = &target {
            if !self.nodes.contains_key(t) {
                self.create_image(t, TextureRef::SolidBlack1x1, None);
            }
            if self.nodes.get(t).is_some_and(|n| n.layer.is_group()) {
                self.push_diag(
                    "CGACT",
                    error::unimplemented(
                        error::code::IMAGEOP_UNSUPPORTED,
                        "image-op target is a layer group: write-to-composite-texture semantics are not evidenced",
                    ),
                );
                return;
            }
        }

        if action.is_meido()
            && !explicit_target
            && [sx, sy, x, y, x2, y2].iter().all(Option::is_none)
            && set2.is_none()
            && set_str.is_none()
            && !self.glyph_chains.contains_key(source)
            && self
                .layer(source)
                .is_some_and(|layer| match &layer.texture {
                    TextureRef::Asset(_) => true,
                    TextureRef::Snapshot(id) => {
                        self.frozen_surface(*id)
                            .is_some_and(|surface| match surface {
                                crate::FrozenSurface::Fill(_) => true,
                                crate::FrozenSurface::Asset(_) => surface.source_file().is_some(),
                            })
                    }
                    _ => false,
                })
        {
            if let Some(gain) = set.as_ref().and_then(EngineValue::as_int) {
                if self.update_surface(source, None, SurfaceEdit::Meido(gain)) {
                    self.next_texture_seq();
                    return;
                }
            }
        }

        if self.lower_glyph_chain(
            &action,
            source,
            target.as_ref(),
            explicit_target,
            set.as_ref(),
            sx,
            sy,
            x,
            y,
        ) {
            return;
        }

        let region_whole = region_covers_whole(
            self.nodes.get(source).and_then(|n| n.layer.image_size()),
            x,
            y,
            x2,
            y2,
        );
        let explicit_target = target.is_some();
        let target = target.or_else(|| Some(source.clone()));
        if action == ImageAction::Rotation
            && [sx, sy, x, y, x2, y2].iter().all(Option::is_none)
            && set2.is_none()
            && set_str.is_none()
            && !self.glyph_chains.contains_key(source)
        {
            if let Some(degrees) = set.as_ref().and_then(EngineValue::as_int) {
                let reuse = target.as_ref() != Some(source);
                if self.update_surface(
                    target.as_ref().unwrap(),
                    None,
                    SurfaceEdit::Rotation(source, degrees, reuse),
                ) {
                    if let Some(node) = self.nodes.get_mut(target.as_ref().unwrap()) {
                        Arc::make_mut(&mut node.layer).alpha_aware = degrees % 180 != 0;
                    }
                    self.next_texture_seq();
                    return;
                }
            }
        }
        let target_base = target
            .as_ref()
            .and_then(|target| self.image_target_base(target));
        let status = if matches!(
            action,
            ImageAction::RectPaint | ImageAction::RectPaint2 | ImageAction::RectPaint3
        ) {
            if explicit_target && target.as_ref() != Some(source) {
                OpStatus::Unimplemented("gfx.imageop.id2.unsupported")
            } else {
                match rect_paint_precheck(self.nodes.get(source), &set, &set2, &set_str, sx, sy) {
                    Ok(()) => OpStatus::Executable,
                    Err(reason) => OpStatus::Unimplemented(reason),
                }
            }
        } else if let Some(transform) = crate::surface::PixelTransform::from_action(&action) {
            if explicit_target && target.as_ref() != Some(source) {
                OpStatus::Unimplemented("gfx.imageop.id2.unsupported")
            } else if x.is_some() || y.is_some() || x2.is_some() || y2.is_some() {
                OpStatus::Unimplemented("gfx.imageop.region.unsupported")
            } else {
                match self
                    .nodes
                    .get(source)
                    .map(|n| (&n.layer.texture, n.layer.texture_status))
                {
                    Some((
                        texture @ (TextureRef::Snapshot(_)
                        | TextureRef::Asset(_)
                        | TextureRef::SolidBlack1x1),
                        LayerStatus::Executable,
                    )) => {
                        let snapshot = matches!(texture, TextureRef::Snapshot(_));
                        if self.update_surface(source, None, SurfaceEdit::Transform(transform)) {
                            self.next_texture_seq();
                            return;
                        }
                        if snapshot {
                            OpStatus::Unimplemented("gfx.imageop.copy_source.unsupported")
                        } else {
                            OpStatus::Executable
                        }
                    }
                    Some((TextureRef::Movie { .. }, LayerStatus::Executable)) => {
                        OpStatus::Executable
                    }
                    _ => OpStatus::Unimplemented("gfx.imageop.copy_source.unsupported"),
                }
            }
        } else if action.is_scale() {
            match (sx, sy) {
                (Some(w), Some(h)) if w > 0.0 && h > 0.0 => match self.nodes.get(source) {
                    Some(n)
                        if matches!(
                            n.layer.texture,
                            TextureRef::Asset(_)
                                | TextureRef::Snapshot(_)
                                | TextureRef::SolidBlack1x1
                                | TextureRef::Movie { .. }
                        ) && n.layer.texture_status == LayerStatus::Executable =>
                    {
                        OpStatus::Executable
                    }
                    _ => OpStatus::Unimplemented("gfx.imageop.copy_source.unsupported"),
                },
                _ => OpStatus::Unimplemented("gfx.imageop.size.missing"),
            }
        } else if action.is_layer_composite() {
            let upper = self.nodes.get(source);
            match (upper, target.as_ref().and_then(|t| self.nodes.get(t))) {
                (Some(upper), Some(lower))
                    if lower.layer.texture_status == LayerStatus::Executable
                        && upper.layer.texture_status == LayerStatus::Executable
                        && matches!(
                            lower.layer.texture,
                            TextureRef::Asset(_)
                                | TextureRef::Snapshot(_)
                                | TextureRef::SolidBlack1x1
                                | TextureRef::Movie { .. }
                        )
                        && matches!(
                            upper.layer.texture,
                            TextureRef::Asset(_)
                                | TextureRef::Snapshot(_)
                                | TextureRef::SolidBlack1x1
                                | TextureRef::Movie { .. }
                        ) =>
                {
                    OpStatus::Executable
                }
                _ => OpStatus::Unimplemented("gfx.imageop.copy_source.unsupported"),
            }
        } else if action.is_in_place_filter() {
            let trim_mask = if action.is_trim() {
                set.as_ref().and_then(EngineValue::as_int)
            } else {
                None
            };
            if explicit_target && target.as_ref() != Some(source) && !action.is_in_place_filter() {
                OpStatus::Unimplemented("gfx.imageop.id2.unsupported")
            } else if action.is_trim() && set.is_some() && trim_mask.is_none() {
                OpStatus::Unimplemented("gfx.imageop.set.type")
            } else if action.is_trim() && trim_mask.is_some_and(|v| !(0..=15).contains(&v)) {
                OpStatus::Unimplemented("gfx.imageop.set.range")
            } else if (x.is_some() || y.is_some() || x2.is_some() || y2.is_some())
                && !action.is_resize()
            {
                OpStatus::Unimplemented("gfx.imageop.region.unsupported")
            } else {
                match self.nodes.get(source) {
                    Some(n)
                        if matches!(
                            n.layer.texture,
                            TextureRef::Asset(_)
                                | TextureRef::Snapshot(_)
                                | TextureRef::SolidBlack1x1
                                | TextureRef::Movie { .. }
                        ) && n.layer.texture_status == LayerStatus::Executable =>
                    {
                        OpStatus::Executable
                    }
                    _ => OpStatus::Unimplemented("gfx.imageop.copy_source.unsupported"),
                }
            }
        } else {
            OpStatus::Unimplemented("gfx.imageop.unsupported")
        };
        let executable = status == OpStatus::Executable;

        let color_only = action.is_color_filter();

        let keeps_text_on_composite = matches!(
            &action,
            ImageAction::Merge
                | ImageAction::Merge2
                | ImageAction::Other("xor")
                | ImageAction::Other("and")
                | ImageAction::Other("mask_alpha")
        );
        let seq = self.next_texture_seq();
        let image_action = action.clone();
        let flag_effect = paint_flag(&image_action, set.as_ref(), region_whole);

        let source_texture = self
            .nodes
            .get(source)
            .map(|n| n.layer.texture.clone())
            .filter(|t| !matches!(t, TextureRef::None));

        let alpha_aware = self.nodes.get(source).is_some_and(|n| n.layer.alpha_aware);

        let source_layer_alpha = self.nodes.get(source).map(|n| n.layer.alpha).unwrap_or(256);

        let target_layer_alpha = target
            .as_ref()
            .or(Some(source))
            .and_then(|id| self.nodes.get(id))
            .map(|n| n.layer.alpha)
            .unwrap_or(256);

        let scaled_size = sx
            .zip(sy)
            .filter(|_| executable && image_action.is_scale())
            .map(|(w, h)| SizeU32 {
                width: w.round() as u32,
                height: h.round() as u32,
            });
        if executable {
            if matches!(image_action, ImageAction::Merge | ImageAction::Merge2)
                && [sx, sy, x2, y2].iter().all(Option::is_none)
                && set.is_none()
                && set2.is_none()
                && set_str.is_none()
            {
                if let (Some(dest), Some(upper)) = (target.as_ref(), self.layer_surface(source)) {
                    let blend = crate::surface::merge::Blend {
                        second: image_action == ImageAction::Merge2,
                        offset: (
                            x.unwrap_or_default().round() as i64,
                            y.unwrap_or_default().round() as i64,
                        ),
                        src_alpha: source_layer_alpha.clamp(0, 256) as u32,
                        dst_alpha: target_layer_alpha.clamp(0, 256) as u32,
                    };
                    if self.update_surface(dest, None, SurfaceEdit::Merge(&upper, blend)) {
                        self.glyph_chains.remove(dest);
                        return;
                    }
                }
            }
            if let (Some(size), Some(dest)) = (scaled_size, target.as_ref()) {
                let region = match (x, y, x2, y2) {
                    (Some(x), Some(y), Some(x2), Some(y2)) if x <= x2 && y <= y2 => {
                        let coords = [x, y, x2, y2];
                        coords
                            .iter()
                            .all(|&v| f64::from(v as i32) == v)
                            .then(|| coords.map(|v| v as i32))
                    }
                    _ => None,
                };
                if image_action == ImageAction::Other("size4")
                    && self
                        .layer_surface_size(source)
                        .is_some_and(|source| source.width / size.width == 0)
                {
                    self.next_texture_seq();
                    return;
                }

                let hundredths = (region.is_none() && region_from_fixed)
                    .then(|| [x, y, x2, y2])
                    .filter(|coords| coords.iter().all(Option::is_some))
                    .map(|coords| coords.map(|v| (v.unwrap_or_default() * 100.0).round() as i64))
                    .filter(|[left, top, right, bottom]| left <= right && top <= bottom);
                let edit = if image_action == ImageAction::Other("size4") {
                    SurfaceEdit::Size4(source, size, region)
                } else if let Some(hundredths) = hundredths {
                    SurfaceEdit::ScaleHundredths(source, size, hundredths)
                } else {
                    SurfaceEdit::Scale(source, size, image_action.is_bilinear_scale(), region)
                };
                if matches!(
                    image_action,
                    ImageAction::SizeNearest
                        | ImageAction::SizeBilinear
                        | ImageAction::Other("size4")
                ) && (region.is_some()
                    || hundredths.is_some()
                    || [x, y, x2, y2].iter().all(Option::is_none))
                    && (1..=8192).contains(&size.width)
                    && (1..=8192).contains(&size.height)
                    && size.width * size.height <= 128 * 1024 * 1024 / 4
                    && self.update_surface(dest, None, edit)
                {
                    self.set_scaled_size(dest, size);
                    return;
                }
            }
            if let Some(paint) = set
                .as_ref()
                .filter(|_| target.as_ref() == Some(source))
                .and_then(EngineValue::as_int)
                .and_then(|value| crate::surface::Paint::new(&image_action, value))
            {
                let region = match (x, y, x2, y2) {
                    (None, None, None, None) => None,
                    _ => Some((
                        x.unwrap_or(0.0).round() as i64,
                        y.unwrap_or(0.0).round() as i64,
                        x2.unwrap_or(i64::MAX as f64).round() as i64,
                        y2.unwrap_or(i64::MAX as f64).round() as i64,
                    )),
                };
                if self.update_surface(
                    source,
                    paint_flag(&image_action, set.as_ref(), region_whole),
                    SurfaceEdit::Repaint(paint, region),
                ) {
                    return;
                }
            }
        }

        let resize_base = if executable && image_action.is_resize() {
            let id = target.as_ref().unwrap_or(&source);
            self.nodes.get(id).and_then(|n| {
                let w = self.query_layer_size(&n.layer, true).ok()?;
                let h = self.query_layer_size(&n.layer, false).ok()?;
                (w > 0 && h > 0).then_some((w as u32, h as u32))
            })
        } else {
            None
        };
        if executable && image_action.is_resize() {
            if let Some((base_w, base_h)) = resize_base {
                let new_w = i64::from(base_w)
                    + x.unwrap_or(0.0).round() as i64
                    + x2.unwrap_or(0.0).round() as i64;
                let new_h = i64::from(base_h)
                    + y.unwrap_or(0.0).round() as i64
                    + y2.unwrap_or(0.0).round() as i64;

                if new_w >= 1 && new_h >= 1 && new_w <= 0x2000 {
                    if let Some(node) = self.nodes.get_mut(target.as_ref().unwrap_or(&source)) {
                        let layer = Arc::make_mut(&mut node.layer);
                        layer.kind = LayerKind::Image {
                            size: Some(SizeU32 {
                                width: new_w as u32,
                                height: new_h as u32,
                            }),
                        };

                        layer.display_rect = None;
                        self.invalidate_order(target.as_ref().unwrap_or(&source));
                    }
                }
            }
        }
        let (texts, texts_signature) = if executable
            && explicit_target
            && target.as_ref() != Some(source)
            && image_action.reads_source_pixels()
        {
            self.source_text_snapshot(source)
        } else {
            (Vec::new(), 0)
        };
        self.push_image_log(ImageOp {
            seq,
            source: source.clone(),
            source2: None,
            source3: None,
            source_texture,
            target_base,
            target: target.clone(),
            texts,
            texts_signature,
            action,
            set,
            set2,
            set_str,
            sx,
            sy,
            x,
            y,
            x2,
            y2,
            region_from_fixed,
            alpha_aware,
            source_alpha: source_layer_alpha,
            target_alpha: target_layer_alpha,
            resize_base,
            status,
        });

        if image_action.is_meido() {
            let t = target.as_ref().unwrap_or(&source);
            if let Some(chain) = self.glyph_chains.get_mut(t) {
                chain.meido_seq = Some(seq);
            }
        }
        if let Some(value) = flag_effect {
            if let Some(node) = self.nodes.get_mut(source) {
                Arc::make_mut(&mut node.layer).alpha_aware = value;
            }
        }

        if let (Some(t), Some(size)) = (target.as_ref(), scaled_size) {
            self.set_scaled_size(t, size);
        }
        if !executable {
            let reason = match status {
                OpStatus::Unimplemented(reason) => reason,
                OpStatus::Executable => unreachable!(),
            };

            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::IMAGEOP_UNSUPPORTED,
                    format!(
                        "image op `{name}` not executed: {reason}; only the raw arguments are recorded,\
                         keeping the layer's existing base image/processed result for drawing"
                    ),
                ),
            );
        } else {
            if color_only {
                return;
            }

            if keeps_text_on_composite {
                return;
            }
            if let Some(t) = target {
                self.clear_layer_texts(&t);
            }
        }
    }

    fn apply_font(&mut self, args: &[ArgValue]) {
        let resolved = self.resolved_owned("FONT", args);
        for r in resolved {
            let Some(name) = r.name.as_deref() else {
                self.arg_slot_missing("FONT", r.slot);
                continue;
            };
            match name {
                "NAME" => match &r.value {
                    Value::Str(b) if b.is_empty() => {
                        self.style.name = None;
                        self.style.font_no = None;
                    }
                    Value::Str(b) => self.style.name = Some(b.clone()),
                    _ => self.arg_type("FONT", name, "string", &r.value),
                },
                "COLOR" => match int_arg(&r.value) {
                    Some(n) => self.style.color = clamp_color(n),
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },
                "COLOR2" => match int_arg(&r.value) {
                    Some(n) if n < 0 => self.style.color2 = None,
                    Some(n) => self.style.color2 = Some(clamp_color(n)),
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },
                "SX" => match int_arg(&r.value) {
                    Some(n) => self.style.size_x = n,
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },
                "SY" => match int_arg(&r.value) {
                    Some(n) => self.style.size_y = n,
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },

                "SIZE" => match int_arg(&r.value) {
                    Some(n) => {
                        self.style.size_x = n;
                        self.style.size_y = n;
                    }
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },
                "BOLD" => self.style.bold = flag_value(&r.value),
                "ANTIALIASING" => self.style.antialias = flag_value(&r.value),
                "DRAWMODE" => match int_arg(&r.value) {
                    Some(n) => self.style.draw_mode = n,
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },

                "GRADATION" => match int_arg(&r.value) {
                    Some(n) => self.style.gradation = n,
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },
                "ROTATION" => match int_arg(&r.value) {
                    Some(n) => self.style.rotation = n,
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },

                "NO" => match int_arg(&r.value) {
                    Some(n) => {
                        self.style.font_no = Some(n);
                    }
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },

                "BNO" => {
                    if let Some(n) = int_arg(&r.value) {
                        self.select_style_slot(n);
                    }
                }
                _ => self.push_diag(
                    "FONT",
                    error::unimplemented(
                        error::code::PARAM_NONVISUAL,
                        format!("FONT argument `{name}` is unclassified"),
                    ),
                ),
            }
        }

        self.style.clamp();

        self.text_layout_cache.borrow_mut().take();
    }

    fn select_style_slot(&mut self, slot: i64) {
        let n = slot.clamp(0, (self.style_slots.len() - 1) as i64) as usize;
        if n == self.style_slot {
            return;
        }

        self.style_slots[self.style_slot] = self.style.clone();
        self.style = self.style_slots[n].clone();
        self.style_slot = n;
        self.text_layout_cache.borrow_mut().take();
    }

    fn clear_layer_texts(&mut self, id: &LayerId) {
        if self.text_surface.layer.as_ref() == Some(id) {
            self.text_surface.glyphs.clear();
            self.text_surface.rev = self.text_surface.rev.wrapping_add(1);
        }
        let Some((draws, images)) = self.text_draws.get(id).map(|texts| {
            (
                texts.draws.len(),
                texts
                    .draws
                    .iter()
                    .filter(|draw| draw.image.is_some())
                    .count(),
            )
        }) else {
            return;
        };
        if draws == 0 {
            return;
        }
        if images > 0 {
            self.push_diag(
                "CGACT",
                error::verbose(
                    error::code::TEXT_IMAGE_GLYPH,
                    format!(
                        "clearing text layer {}: dropped {} image glyphs (of {} total)",
                        id.display(),
                        images,
                        draws
                    ),
                ),
            );
        }
        self.text_revision_seq = self.text_revision_seq.wrapping_add(1);
        let seq = self.text_revision_seq;
        if let Some(texts) = self.text_draws.get_mut(id) {
            texts.draws.clear();
            texts.seen.clear();
            texts.dropped = 0;
            texts.revision = seq;
        }
        self.bump_text_draws();
    }

    fn w0() -> LayerId {
        LayerId::new(b":/W0".to_vec())
    }

    fn is_main_group(&self, id: &LayerId) -> bool {
        self.windows
            .get(&0)
            .and_then(|w| w.layer_set.as_ref())
            .unwrap_or(&self.config.main_layer_set)
            == id
    }

    fn is_window_root(&self, id: &LayerId) -> bool {
        self.is_main_group(id)
            || self
                .windows
                .values()
                .any(|w| w.layer_set.as_ref() == Some(id))
    }

    fn set_canvas_size(&self, id: &LayerId, layer: &Layer) -> SizeU32 {
        layer.group_size().unwrap_or_else(|| {
            if self.is_window_root(id) {
                viewport_to_size(self.config.viewport)
            } else {
                SizeU32 {
                    width: 0,
                    height: 0,
                }
            }
        })
    }

    fn resolved_owned(&self, command: &str, args: &[ArgValue]) -> Vec<OwnedArg> {
        let names = self.params.names_for(command).unwrap_or(&[]);

        let mut out = Vec::with_capacity(args.len());
        for a in args {
            out.push(OwnedArg {
                name: names.get(usize::from(a.slot)).cloned().flatten(),
                slot: a.slot,
                value: a.value.clone(),
            });
        }
        out
    }

    pub fn take_preloads(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.preload_pending)
            .into_iter()
            .collect()
    }

    fn next_seq(&mut self) -> u64 {
        let s = self.seq;
        self.seq += 1;
        s
    }

    fn next_copy(&mut self) -> u64 {
        let c = self.copy_seq;
        self.copy_seq += 1;
        c
    }

    fn next_texture_seq(&mut self) -> u64 {
        let s = self.texture_seq;
        self.texture_seq += 1;
        s
    }

    fn ensure_w0(&mut self) {
        let w0 = Self::w0();
        if self.nodes.contains_key(&w0) {
            return;
        }
        let layer = Layer {
            id: w0.clone(),
            seq: self.next_seq(),
            z: 0,
            alpha: 256,
            pending_alpha: 0,
            pending_alpha_dirty: false,
            blend: BlendMode::Normal,
            visible: true,
            pending_visible: false,
            pending_visible_dirty: false,
            kind: LayerKind::Group {
                size: Some(viewport_to_size(self.config.viewport)),
            },
            texture: TextureRef::None,
            display_rect: None,
            fill: None,
            parts: Vec::new(),
            transform: Default::default(),
            mask: None,
            transition: None,
            clip: None,
            tex: 0,
            alpha_aware: false,
            movie: None,
            status: LayerStatus::Executable,
            texture_status: LayerStatus::Executable,
            param_status: LayerStatus::Executable,
            extra: BTreeMap::new(),
        };
        *self.frame_order.get_mut() = None;
        self.roots.insert(w0.clone());
        self.nodes.insert(
            w0,
            Node {
                layer: Arc::new(layer),
                parent: None,
                children: rustc_hash::FxHashSet::default(),
                order: std::cell::RefCell::new(None),
                composite: Default::default(),
            },
        );
    }

    fn create_group(&mut self, path: &LayerId) {
        if self.nodes.contains_key(path) {
            return;
        }
        self.baked_images.borrow_mut().remove(path);
        self.ensure_parents(path);
        let layer = Layer {
            id: path.clone(),
            seq: self.next_seq(),
            z: 0,
            alpha: 256,
            pending_alpha: 0,
            pending_alpha_dirty: false,
            blend: BlendMode::Normal,
            visible: true,
            pending_visible: false,
            pending_visible_dirty: false,
            kind: LayerKind::Group { size: None },
            texture: TextureRef::None,
            display_rect: None,
            fill: None,
            parts: Vec::new(),
            transform: Default::default(),
            mask: None,
            transition: None,
            clip: None,
            tex: 0,
            alpha_aware: false,
            movie: None,
            status: LayerStatus::Executable,
            texture_status: LayerStatus::Executable,
            param_status: LayerStatus::Executable,
            extra: BTreeMap::new(),
        };
        self.insert_node(path, layer);
    }

    fn create_image(&mut self, path: &LayerId, texture: TextureRef, size: Option<SizeU32>) {
        if self.nodes.contains_key(path) {
            return;
        }

        self.glyph_chains.remove(path);
        self.layer_tail.remove(path);

        self.baked_images.borrow_mut().remove(path);

        let frame_start = self.frame_start_seq;
        if self.image_target_counts.contains_key(path)
            || self.image_source_counts.contains_key(path)
        {
            let previous_len = self.image_log.len();
            self.image_log.retain(|i| {
                let target = i.target.as_ref().unwrap_or(&i.source);
                if target == path {
                    return i.seq >= frame_start;
                }
                if i.source == *path {
                    let immutable_source = matches!(
                        i.source_texture,
                        Some(
                            TextureRef::Snapshot(_)
                                | TextureRef::Asset(_)
                                | TextureRef::Movie { .. }
                        )
                    );
                    return i.seq >= frame_start || immutable_source;
                }
                true
            });
            if self.image_log.len() != previous_len {
                self.rebuild_log_indices();
            }
        }
        self.ensure_parents(path);
        let layer = Layer {
            id: path.clone(),
            seq: self.next_seq(),
            z: 0,
            alpha: 256,
            pending_alpha: 0,
            pending_alpha_dirty: false,
            blend: BlendMode::Normal,
            visible: true,
            pending_visible: false,
            pending_visible_dirty: false,
            kind: LayerKind::Image { size },
            texture,
            display_rect: None,
            fill: None,
            parts: Vec::new(),
            transform: Default::default(),
            mask: None,
            transition: None,
            clip: None,
            tex: 0,
            alpha_aware: false,
            movie: None,
            status: LayerStatus::Executable,
            texture_status: LayerStatus::Executable,
            param_status: LayerStatus::Executable,
            extra: BTreeMap::new(),
        };
        self.insert_node(path, layer);
    }

    fn ensure_parents(&mut self, path: &LayerId) {
        let mut missing = Vec::new();
        let mut cur = path::parent(path);
        while let Some(p) = cur {
            if path::is_root(&p) || self.nodes.contains_key(&p) {
                break;
            }
            missing.push(p.clone());
            cur = path::parent(&p);
        }
        for p in missing.into_iter().rev() {
            self.create_group(&p);

            if let Some(node) = self.nodes.get_mut(&p) {
                Arc::make_mut(&mut node.layer).kind = LayerKind::Group {
                    size: Some(viewport_to_size(self.config.viewport)),
                };
            }
        }
    }

    fn insert_node(&mut self, path: &LayerId, layer: Layer) {
        self.pending_removed.remove(path);
        let parent = path::parent(path).filter(|p| !path::is_root(p));
        *self.frame_order.get_mut() = None;
        self.nodes.insert(
            path.clone(),
            Node {
                layer: Arc::new(layer),
                parent: parent.clone(),
                children: rustc_hash::FxHashSet::default(),
                order: std::cell::RefCell::new(None),
                composite: Default::default(),
            },
        );
        if let Some(parent) = parent {
            if let Some(p) = self.nodes.get_mut(&parent) {
                p.children.insert(path.clone());

                *p.order.borrow_mut() = None;
            }

            self.invalidate_order(&parent);
        } else {
            self.roots.insert(path.clone());
        }
    }

    fn remove_subtree(&mut self, path: &LayerId) -> BTreeSet<LayerId> {
        *self.frame_order.get_mut() = None;
        let mut removed = BTreeSet::new();
        let mut stack = vec![path.clone()];
        while let Some(p) = stack.pop() {
            if let Some(node) = self.nodes.remove(&p) {
                if node.parent.is_none() {
                    self.roots.remove(&p);
                }
                removed.insert(p.clone());

                stack.extend(node.children);
            }
        }
        if let Some(parent) = path::parent(path).filter(|p| !path::is_root(p)) {
            if let Some(p) = self.nodes.get_mut(&parent) {
                p.children.remove(path);
                *p.order.borrow_mut() = None;
            }

            self.invalidate_order(&parent);
        }

        removed
    }

    fn flush_pending_removals(&mut self) {
        if self.pending_removed.is_empty() {
            return;
        }
        let removed = std::mem::take(&mut self.pending_removed);
        self.drop_ops_for(&removed);
        self.glyph_chains.retain(|id, _| !removed.contains(id));

        self.layer_tail.retain(|id, _| !removed.contains(id));
    }

    fn drop_ops_for(&mut self, removed: &rustc_hash::FxHashSet<LayerId>) {
        if removed
            .iter()
            .any(|id| self.copy_dest_counts.contains_key(id))
        {
            self.prune_copy_log(|c| removed.contains(&c.dest));
        }
        if removed.is_empty() {
            return;
        }

        let no_image_ops = !removed
            .iter()
            .any(|id| self.image_target_counts.contains_key(id));
        let mut needed: rustc_hash::FxHashSet<LayerId> = rustc_hash::FxHashSet::default();

        if !no_image_ops {
            for copy in &self.copy_log {
                if let CopySource::Layer(id) = &copy.source {
                    if removed.contains(id) {
                        needed.insert(id.clone());
                    }
                }
            }
        }
        let mut keep = vec![true; self.image_log.len()];
        if !no_image_ops {
            let snapshot_layers: Option<std::rc::Rc<std::collections::HashSet<LayerId>>> =
                if self.screen_snapshots.is_empty() {
                    None
                } else {
                    let rev = self.snapshot_layers_rev;
                    let mut cache = self.snapshot_layers_cache.borrow_mut();
                    if cache
                        .as_ref()
                        .is_none_or(|(cached_rev, _)| *cached_rev != rev)
                    {
                        let set: std::collections::HashSet<LayerId> = self
                            .screen_snapshots
                            .values()
                            .flat_map(|snap| snap.layer_ids.iter().cloned())
                            .collect();
                        *cache = Some((rev, std::rc::Rc::new(set)));
                    }
                    cache.as_ref().map(|(_, set)| std::rc::Rc::clone(set))
                };
            for i in (0..self.image_log.len()).rev() {
                let op = &self.image_log[i];

                let target = op.target.as_ref().unwrap_or(&op.source);
                if removed.contains(target) && !needed.contains(target) {
                    let in_snapshot = snapshot_layers
                        .as_ref()
                        .is_some_and(|set| set.contains(target));
                    if in_snapshot {
                        needed.insert(target.clone());
                    } else {
                        keep[i] = false;
                        continue;
                    }
                }
                if removed.contains(&op.source) {
                    needed.insert(op.source.clone());
                }
            }
        }
        if keep.iter().any(|keep| !*keep) {
            let mut dropped: Vec<ImageOp> = Vec::new();
            let mut index = 0usize;
            self.image_log.retain(|op| {
                let result = keep.get(index).copied().unwrap_or(true);
                index += 1;
                if !result {
                    dropped.push(op.clone());
                }
                result
            });
            for op in &dropped {
                self.index_forget_image(op);
            }
        }

        if removed
            .iter()
            .any(|id| self.copy_dest_counts.contains_key(id))
        {
            self.prune_copy_log(|c| removed.contains(&c.dest));
        }
    }

    fn prune_replaced_copy(&mut self, dest: &LayerId, current: CopyId) {
        match self.copy_dest_counts.get(dest).copied() {
            Some(1) => return,
            Some(2) if self.copy_log_dropped == 0 => {}
            _ => return self.prune_copy_log(|c| c.dest == *dest && c.id != current),
        }
        let prev = self
            .copy_log
            .last()
            .and_then(|op| match &op.dest_texture_before {
                Some(TextureRef::Snapshot(id)) => {
                    self.copy_log.binary_search_by_key(id, |c| c.id).ok()
                }
                _ => None,
            });
        let is_previous = |op: &CopyOp| op.dest == *dest && op.id != current;
        let Some(pos) = prev
            .filter(|&pos| is_previous(&self.copy_log[pos]))
            .or_else(|| self.copy_log.iter().rposition(is_previous))
        else {
            return self.prune_copy_log(is_previous);
        };
        let id = self.copy_log[pos].id;
        if self.screen_snapshots.contains_key(&id)
            || self
                .screen_snapshots
                .values()
                .any(|snap| snap.snapshot_textures.contains(&id))
        {
            return self.prune_copy_log(|c| c.dest == *dest && c.id != current);
        }
        let source = Some(TextureRef::Snapshot(id));
        if self.image_log.iter().any(|op| op.source_texture == source)
            || self
                .copy_log
                .iter()
                .any(|op| op.id != id && op.source_texture == source)
        {
            return;
        }
        let old = self.copy_log.remove(pos);
        self.index_forget_copy(&old);
        self.release_copy_metadata(id);
    }

    fn prune_copy_log(&mut self, remove: impl Fn(&CopyOp) -> bool) {
        let count = self.copy_log.len();

        if !self.copy_log.iter().any(&remove) {
            return;
        }

        let mut keep: Vec<bool> = (0..count)
            .map(|i| {
                let copy = &self.copy_log[i];

                let dest_holds = self.nodes.get(&copy.dest).is_some_and(
                    |n| matches!(n.layer.texture, TextureRef::Snapshot(id) if id == copy.id),
                );
                !remove(copy)
                    || dest_holds
                    || self
                        .screen_snapshots
                        .get(&copy.id)
                        .is_some_and(|snapshot| snapshot.frame == self.frame)
            })
            .collect();

        loop {
            let live: rustc_hash::FxHashSet<CopyId> = self
                .copy_log
                .iter()
                .zip(&keep)
                .filter(|(_, keep)| **keep)
                .map(|(copy, _)| copy.id)
                .collect();
            let mut needed: rustc_hash::FxHashSet<CopyId> = rustc_hash::FxHashSet::default();

            for image in &self.image_log {
                if let Some(TextureRef::Snapshot(id)) = &image.source_texture {
                    needed.insert(*id);
                }
            }
            for (copy, keep) in self.copy_log.iter().zip(&keep) {
                if !*keep {
                    continue;
                }
                if let Some(TextureRef::Snapshot(id)) = &copy.source_texture {
                    needed.insert(*id);
                }
            }

            if !self.screen_snapshots.is_empty() {
                for (id, snapshot) in &self.screen_snapshots {
                    if live.contains(id) {
                        needed.extend(snapshot.snapshot_textures.iter().copied());
                    }
                }
            }
            let mut changed = false;
            for (copy, keep) in self.copy_log.iter().zip(&mut keep) {
                if !*keep && needed.contains(&copy.id) {
                    *keep = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let mut index = 0usize;
        self.copy_log.retain(|_| {
            let result = match keep.get(index) {
                Some(keep_it) => *keep_it,
                None => true,
            };
            index += 1;
            result
        });

        self.rebuild_log_indices();

        let live: rustc_hash::FxHashSet<CopyId> = self.copy_log.iter().map(|c| c.id).collect();
        self.baked_copies
            .borrow_mut()
            .retain(|id| live.contains(id));
        self.screen_snapshots
            .retain(|id, snapshot| live.contains(id) || snapshot.frame == self.frame);
        self.snapshot_layers_rev = self.snapshot_layers_rev.wrapping_add(1);

        self.snapshot_sizes.retain(|id, _| live.contains(id));
        self.snapshot_origins.retain(|id, _| live.contains(id));
        self.snapshot_files.retain(|id, _| live.contains(id));
        self.snapshot_sources.retain(|id, _| live.contains(id));
        self.snapshot_regions.retain(|id, _| live.contains(id));
    }

    fn child_order(&self, node: &Node) -> std::rc::Rc<[LayerId]> {
        if let Some(hit) = node.order.borrow().as_ref() {
            return std::rc::Rc::clone(hit);
        }
        let sorted = self.build_order(&node.children);
        *node.order.borrow_mut() = Some(std::rc::Rc::clone(&sorted));
        sorted
    }

    fn sorted_children<'a>(
        &'a self,
        parent: Option<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) -> std::rc::Rc<[&'a LayerId]> {
        if let Some(hit) = cache.sorted.get(&parent) {
            return std::rc::Rc::clone(hit);
        }
        let sorted: std::rc::Rc<[&'a LayerId]> = if let Some(parent) = parent {
            self.nodes
                .get(parent)
                .map(|node| {
                    self.child_order(node)
                        .iter()
                        .map(|id| &self.nodes[id].layer.id)
                        .collect()
                })
                .unwrap_or_default()
        } else {
            let mut roots: Vec<_> = self
                .roots
                .iter()
                .filter_map(|id| self.nodes.get(id))
                .filter(|node| !node.hidden_leaf())
                .map(|node| (node.layer.z, node.layer.seq, &node.layer.id))
                .collect();
            roots.sort_unstable();
            roots.into_iter().map(|(_, _, id)| id).collect()
        };
        cache.sorted.insert(parent, std::rc::Rc::clone(&sorted));
        sorted
    }

    fn build_order(&self, children: &rustc_hash::FxHashSet<LayerId>) -> std::rc::Rc<[LayerId]> {
        let mut keyed: Vec<(i64, u64, LayerId)> = children
            .iter()
            .filter_map(|id| {
                let node = self.nodes.get(id)?;
                if node.hidden_leaf() {
                    return None;
                }
                Some((node.layer.z, node.layer.seq, id.clone()))
            })
            .collect();

        keyed.sort_unstable();
        keyed
            .into_iter()
            .map(|(_, _, id)| id)
            .collect::<Vec<_>>()
            .into()
    }

    fn has_later_same_z_sibling(&self, id: &LayerId, z: i64) -> bool {
        let Some(node) = self.nodes.get(id) else {
            return false;
        };
        let seq = node.layer.seq;
        let siblings = match node.parent.as_ref().and_then(|p| self.nodes.get(p)) {
            Some(parent) => &parent.children,
            None => &self.roots,
        };
        siblings.iter().any(|sib_id| {
            sib_id != id
                && self
                    .nodes
                    .get(sib_id)
                    .is_some_and(|sib| sib.layer.z == z && sib.layer.seq > seq)
        })
    }

    fn reinsert_z_tail(&mut self, id: &LayerId, prev_z: i64, new_z: i64) -> bool {
        if new_z == prev_z && !self.has_later_same_z_sibling(id, new_z) {
            return false;
        }
        let seq = self.next_seq();
        if let Some(node) = self.nodes.get_mut(id) {
            Arc::make_mut(&mut node.layer).seq = seq;
            return true;
        }
        false
    }

    fn invalidate_order(&self, id: &LayerId) {
        self.frame_order.borrow_mut().take();
        let Some(parent) = self.nodes.get(id).and_then(|n| n.parent.as_ref()) else {
            return;
        };
        if let Some(p) = self.nodes.get(parent) {
            *p.order.borrow_mut() = None;
        }
    }

    fn group_has_visible_content<'a>(
        &'a self,
        id: &'a LayerId,
        cache: &mut ProbeCache<'a>,
    ) -> bool {
        if let Some(hit) = cache.visible.get(id) {
            return *hit;
        }
        let result = self.group_has_visible_content_uncached(id);
        cache.visible.insert(id, result);
        result
    }

    fn group_has_visible_content_uncached(&self, id: &LayerId) -> bool {
        let Some(node) = self.nodes.get(id) else {
            return false;
        };
        let mut stack: Vec<&LayerId> = node.children.iter().collect();
        let mut seen = rustc_hash::FxHashSet::default();
        while let Some(c) = stack.pop() {
            if !seen.insert(c) {
                continue;
            }
            let Some(n) = self.nodes.get(c) else {
                continue;
            };
            if n.layer.is_group() {
                if n.layer.visible {
                    stack.extend(n.children.iter());
                }
            } else {
                if n.layer.visible && !matches!(n.layer.texture, TextureRef::None) {
                    return true;
                }

                stack.extend(n.children.iter());
            }
        }
        false
    }

    fn build_group_passes<'a>(
        &'a self,
        out: &mut Vec<Pass>,
        emitted: &mut rustc_hash::FxHashSet<&'a LayerId>,
        produced: &rustc_hash::FxHashSet<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) {
        let mut order: Vec<&'a LayerId> = Vec::new();
        let mut stack: Vec<(&'a LayerId, bool)> = self
            .sorted_children(None, cache)
            .iter()
            .rev()
            .map(|&id| (id, false))
            .collect();
        while let Some((id, expanded)) = stack.pop() {
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            if expanded {
                if node.layer.is_group() {
                    order.push(id);
                }
                continue;
            }
            if node.layer.is_group() {
                stack.push((id, true));
            }
            if node.children.is_empty() {
                continue;
            }
            for &child in self.sorted_children(Some(id), cache).iter().rev() {
                stack.push((child, false));
            }
        }

        let main = self
            .windows
            .get(&0)
            .and_then(|w| w.layer_set.as_ref())
            .unwrap_or(&self.config.main_layer_set);
        for id in order {
            if id == main {
                continue;
            }

            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            let size = self.set_canvas_size(id, &node.layer);
            if size.width == 0 || size.height == 0 {
                continue;
            }
            let mut ops = Vec::new();
            self.emit_children_ops(id, &mut ops, emitted, produced, cache);
            if ops.is_empty() {
                continue;
            }
            out.push(Pass {
                target: PassTarget::Offscreen(id.clone()),
                ops,
                clear: Some(Clear::explicit([0, 0, 0, 0])),
            });
            emitted.insert(id);
        }
    }

    fn emit_node_ops<'a>(
        &'a self,
        id: &'a LayerId,
        out: &mut Vec<Op>,
        emitted: &rustc_hash::FxHashSet<&'a LayerId>,
        produced: &rustc_hash::FxHashSet<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) {
        let Some(node) = self.nodes.get(id) else {
            return;
        };
        if node.layer.is_group() {
            if node.layer.visible
                && emitted.contains(id)
                && self.group_has_visible_content(id, cache)
            {
                if let Some(op) = self.group_transition_op(id, &node.layer, cache) {
                    out.push(op);
                } else {
                    out.push(Op::Group(crate::group::GroupDraw {
                        layer: Arc::clone(&node.layer),
                        offscreen: id.clone(),
                    }));
                }
            }
            return;
        }
        self.emit_image_subtree(id, out, emitted, produced, cache);
    }

    fn group_transition_op<'a>(
        &'a self,
        id: &'a LayerId,
        layer: &'a Arc<Layer>,
        cache: &mut ProbeCache<'a>,
    ) -> Option<Op> {
        let t = layer.transition.as_ref()?;
        let fade = t.fade_value()?;
        let tid = t.tid.as_ref()?;
        let to = self.transition_pair(tid, cache)?;
        let mut l = Arc::clone(layer);
        Arc::make_mut(&mut l).set_texture_status(LayerStatus::Executable);
        Some(Op::Transition(TransitionDraw {
            from: TextureRef::Offscreen(id.clone()),
            to: Some(to),
            to_base: None,
            fade,
            t: t.t,
            ta: t.ta,
            tid: t.tid.clone(),
            from_layer: Some(id.clone()),

            to_layer: Some(tid.clone()),

            mask_transform: MaskTransform::default(),
            layer: l,
        }))
    }

    fn emit_children_ops<'a>(
        &'a self,
        parent: &'a LayerId,
        out: &mut Vec<Op>,
        emitted: &rustc_hash::FxHashSet<&'a LayerId>,
        produced: &rustc_hash::FxHashSet<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) {
        for &child in self.sorted_children(Some(parent), cache).iter() {
            self.emit_node_ops(child, out, emitted, produced, cache);
        }
    }

    fn collect_composited(
        &self,
        roots: &[LayerId],
        _cache: &mut ProbeCache,
    ) -> rustc_hash::FxHashSet<LayerId> {
        let mut out = rustc_hash::FxHashSet::default();
        let mut stack: Vec<(LayerId, bool)> = roots.iter().cloned().map(|id| (id, true)).collect();
        while let Some((id, is_root)) = stack.pop() {
            let Some(node) = self.nodes.get(&id) else {
                continue;
            };
            let keep = if node.layer.is_group() {
                is_root || node.layer.visible
            } else {
                node.layer.visible && node.layer.alpha > 0
            };
            if !node.children.is_empty() {
                for child in self.child_order(node).iter() {
                    stack.push((child.clone(), false));
                }
            }
            if keep {
                out.insert(id);
            }
        }
        out
    }

    fn for_each_op_layer<'a>(op: &'a Op, mut f: impl FnMut(&'a LayerId)) {
        match op {
            Op::Layer(layer) => {
                f(&layer.id);
                if let Some(mask) = &layer.mask {
                    f(mask);
                }
            }
            Op::Group(group) => {
                f(&group.layer.id);
                f(&group.offscreen);
                if let Some(mask) = &group.layer.mask {
                    f(mask);
                }
            }
            Op::Transition(t) => {
                f(&t.layer.id);
                if let Some(id) = &t.from_layer {
                    f(id);
                }
                if let Some(id) = t.tid.as_ref() {
                    f(id);
                }
                if let Some(id) = &t.to_layer {
                    f(id);
                }
                if let Some(mask) = &t.layer.mask {
                    f(mask);
                }
            }
            Op::Mask(m) => {
                f(&m.layer.id);
                f(&m.mask);
            }
            Op::Copy(c) => {
                f(&c.dest);
                match &c.source {
                    CopySource::Layer(id) | CopySource::Group(id) | CopySource::Screen(id) => f(id),
                }
            }
            Op::Image(i) => {
                f(&i.source);
                if let Some(id) = &i.source2 {
                    f(id);
                }
                if let Some(id) = &i.source3 {
                    f(id);
                }
                if let Some(target) = &i.target {
                    f(target);
                }
            }
        }
    }

    fn surface_producers(&self) -> rustc_hash::FxHashSet<&LayerId> {
        let mut produced = rustc_hash::FxHashSet::default();
        for image in &self.image_log {
            if image.status == OpStatus::Executable {
                produced.insert(image.target.as_ref().unwrap_or(&image.source));
            }
        }
        for copy in &self.copy_log {
            if copy.status == OpStatus::Executable {
                produced.insert(&copy.dest);
            }
        }
        produced
    }

    fn emit_image_subtree<'a>(
        &'a self,
        id: &'a LayerId,
        out: &mut Vec<Op>,
        emitted: &rustc_hash::FxHashSet<&'a LayerId>,
        produced: &rustc_hash::FxHashSet<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) {
        enum Frame<'a> {
            Enter(&'a LayerId),
            Group(&'a LayerId),
            Emit(&'a LayerId),
        }
        let mut stack = vec![Frame::Enter(id)];
        while let Some(frame) = stack.pop() {
            match frame {
                Frame::Enter(id) => {
                    let Some(_node) = self.nodes.get(id) else {
                        continue;
                    };
                    stack.push(Frame::Emit(id));
                    for &child in self.sorted_children(Some(id), cache).iter().rev() {
                        if self.nodes.get(child).is_some_and(|n| n.layer.is_group()) {
                            stack.push(Frame::Group(child));
                        } else {
                            stack.push(Frame::Enter(child));
                        }
                    }
                }
                Frame::Group(id) => {
                    let Some(node) = self.nodes.get(id) else {
                        continue;
                    };
                    if node.layer.visible
                        && emitted.contains(id)
                        && self.group_has_visible_content(id, cache)
                    {
                        if let Some(op) = self.group_transition_op(id, &node.layer, cache) {
                            out.push(op);
                        } else {
                            out.push(Op::Group(crate::group::GroupDraw {
                                layer: Arc::clone(&node.layer),
                                offscreen: id.clone(),
                            }));
                        }
                    }
                }
                Frame::Emit(id) => {
                    let Some(node) = self.nodes.get(id) else {
                        continue;
                    };

                    let has_surface =
                        !matches!(node.layer.texture, TextureRef::None) || produced.contains(id);
                    if node.layer.visible && has_surface && node.layer.alpha > 0 {
                        out.push(self.op_for_layer(&node.layer, cache));
                    }
                }
            }
        }
    }

    fn op_for_layer<'a>(&'a self, layer: &'a Arc<Layer>, cache: &mut ProbeCache<'a>) -> Op {
        if !layer.parts.is_empty() {
            let mut l = Arc::clone(layer);
            Arc::make_mut(&mut l)
                .set_texture_status(LayerStatus::Unimplemented("gfx.parts.unsupported"));
            return Op::Layer(l);
        }

        if let Some(t) = &layer.transition {
            if let (Some(fade), Some(tid)) = (t.fade_value(), t.tid.as_ref()) {
                let from = layer.texture.clone();
                let to = self.transition_pair(tid, cache);
                if let Some(to) = to {
                    let mut l = Arc::clone(layer);
                    Arc::make_mut(&mut l).set_texture_status(LayerStatus::Executable);

                    let to_base = self.transition_mask_base(tid, cache);

                    let mask_transform = if to_base.is_some() {
                        self.transition_mask_transform(tid, cache)
                    } else {
                        MaskTransform::default()
                    };
                    return Op::Transition(TransitionDraw {
                        from,
                        to: Some(to),
                        to_base,
                        fade,
                        t: t.t,
                        ta: t.ta,
                        tid: t.tid.clone(),
                        from_layer: Some(layer.id.clone()),
                        to_layer: Some(tid.clone()),
                        mask_transform,
                        layer: l,
                    });
                }
            }
        }

        Op::Layer(Arc::clone(layer))
    }

    fn transition_pair<'a>(
        &'a self,
        tid: &'a LayerId,
        cache: &mut ProbeCache<'a>,
    ) -> Option<TextureRef> {
        self.nodes.get(tid).and_then(|n| {
            if n.layer.is_group() {
                if self.group_has_visible_content(tid, cache) {
                    Some(TextureRef::Offscreen(tid.clone()))
                } else {
                    None
                }
            } else {
                Some(n.layer.texture.clone())
            }
        })
    }

    fn transition_mask_base<'a>(
        &'a self,
        tid: &'a LayerId,
        cache: &mut ProbeCache<'a>,
    ) -> Option<TextureRef> {
        if let Some(hit) = cache.mask_base.get(tid) {
            return hit.clone();
        }
        let result = self.transition_mask_base_uncached(tid);
        cache.mask_base.insert(tid, result.clone());
        result
    }

    fn transition_mask_base_uncached(&self, tid: &LayerId) -> Option<TextureRef> {
        let node = self.nodes.get(tid)?;
        if !matches!(
            node.layer.texture,
            TextureRef::None | TextureRef::SolidBlack1x1
        ) {
            return Some(node.layer.texture.clone());
        }
        self.image_log.iter().rev().find_map(|op| {
            if op.target.as_ref() != Some(tid) || op.status != OpStatus::Executable {
                return None;
            }
            if !matches!(
                op.action,
                ImageAction::SizeNearest | ImageAction::SizeBilinear
            ) {
                return None;
            }
            match &op.source_texture {
                Some(texture)
                    if !matches!(texture, TextureRef::None | TextureRef::SolidBlack1x1) =>
                {
                    Some(texture.clone())
                }
                _ => None,
            }
        })
    }

    fn transition_mask_transform<'a>(
        &'a self,
        tid: &'a LayerId,
        cache: &mut ProbeCache<'a>,
    ) -> MaskTransform {
        if let Some(hit) = cache.mask_transform.get(tid) {
            return *hit;
        }
        let mut transform = MaskTransform::default();
        for op in &self.image_log {
            if op.target.as_ref() != Some(tid) || op.status != OpStatus::Executable {
                continue;
            }
            match op.action {
                ImageAction::Reverse => transform.reverse = !transform.reverse,
                ImageAction::Horizontal => transform.flip_h = !transform.flip_h,
                ImageAction::Vertical => transform.flip_v = !transform.flip_v,
                _ => {}
            }
        }
        cache.mask_transform.insert(tid, transform);
        transform
    }

    fn diag_at(&self) -> Option<error::DiagAt> {
        let (script, pc) = self.cur_call?;
        Some(error::DiagAt {
            script: format!("s{script}"),
            pc,
            cmd: Some(self.cur_call_cmd.clone()),
        })
    }

    fn push_diag(&mut self, command: &str, d: Diag) {
        self.diags_rev = self.diags_rev.wrapping_add(1);

        let same_as_last = self
            .last_diag_key
            .as_ref()
            .is_some_and(|k| k.0 == d.code.as_ref() && k.1 == command && k.2 == d.detail);
        if same_as_last {
            let cur = self.cur_call;
            let label = cur.map(|(script, _)| self.script_label(script));
            if let Some(key) = self.last_diag_key.as_ref() {
                if let Some(existing) = self.diags.get_mut(&**key) {
                    existing.count = existing.count.saturating_add(1);

                    if let (Some(label), Some((_, pc))) = (label, cur) {
                        note_at(existing, &label, pc, &self.cur_call_cmd);
                    }
                    return;
                }
            }
        }
        let at = self.diag_at();
        let key: std::rc::Rc<(String, String, String)> =
            std::rc::Rc::new((d.code.to_string(), command.to_string(), d.detail.clone()));
        match self.diags.get_mut(&*key) {
            Some(existing) => {
                existing.count = existing.count.saturating_add(1);
                if let Some(at) = at {
                    existing.push_at(&at);
                }
            }
            None => {
                let mut frame_diag = error::FrameDiag::new(
                    d.code.to_string(),
                    d.severity,
                    command,
                    d.detail.clone(),
                );
                if let Some(at) = at {
                    frame_diag.push_at(&at);
                }
                self.diags.insert(std::rc::Rc::clone(&key), frame_diag);
            }
        }
        self.last_diag_key = Some(key);
    }

    fn script_label(&mut self, script: u32) -> std::rc::Rc<str> {
        if let Some(hit) = self.script_labels.get(&script) {
            return std::rc::Rc::clone(hit);
        }
        let label: std::rc::Rc<str> = std::rc::Rc::from(format!("s{script}").as_str());
        self.script_labels
            .insert(script, std::rc::Rc::clone(&label));
        label
    }

    fn push_copy_log(&mut self, op: CopyOp) {
        if self.copy_log.len() >= MAX_OP_LOG {
            let drop = self.copy_log.len() / 2;
            self.copy_log.drain(..drop);
            self.copy_log_dropped += drop as u64;
            self.rebuild_log_indices();
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::LOG_TRUNCATED,
                    format!("the copy log hit the {MAX_OP_LOG} cap; the oldest entry was dropped"),
                ),
            );
        }
        self.index_note_copy(&op);
        self.copy_log.push(op);
    }

    fn push_image_log(&mut self, op: ImageOp) {
        let whole_layer = region_covers_whole(
            op.target
                .as_ref()
                .or(Some(&op.source))
                .and_then(|id| self.nodes.get(id))
                .and_then(|n| n.layer.image_size()),
            op.x,
            op.y,
            op.x2,
            op.y2,
        );
        let flag_effect = paint_flag(&op.action, op.set.as_ref(), whole_layer);
        if let Some(value) = flag_effect {
            if let Some(node) = self.nodes.get_mut(op.target.as_ref().unwrap_or(&op.source)) {
                Arc::make_mut(&mut node.layer).alpha_aware = value;
            }
        }
        self.supersede_image_op(&op);
        self.supersede_full_paint(&op);
        if self.image_log.len() >= MAX_OP_LOG {
            let drop = self.image_log.len() / 2;
            self.image_log.drain(..drop);
            self.baked_images.borrow_mut().clear();
            self.image_log_dropped += drop as u64;
            self.rebuild_log_indices();
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::LOG_TRUNCATED,
                    format!("the image log hit the {MAX_OP_LOG} cap; the oldest entry was dropped"),
                ),
            );
        }
        self.index_note_image(&op);
        self.image_log.push(op);
    }

    fn index_note_copy(&mut self, op: &CopyOp) {
        if op.status == OpStatus::Executable {
            self.note_snapshot_read(op.source_texture.as_ref(), op.seq);
        }
        *self.copy_dest_counts.entry(op.dest.clone()).or_insert(0) += 1;
    }

    fn index_note_image(&mut self, op: &ImageOp) {
        if op.status == OpStatus::Executable {
            self.note_snapshot_read(op.source_texture.as_ref(), op.seq);
        }
        let target = op.target.as_ref().unwrap_or(&op.source);
        *self
            .image_source_counts
            .entry(op.source.clone())
            .or_insert(0) += 1;
        *self.image_target_counts.entry(target.clone()).or_insert(0) += 1;
        let tail = self.layer_tail.entry(target.clone()).or_default();
        if op.status != OpStatus::Executable || !op.action.is_meido() || target != &op.source {
            tail.last_non_meido_seq = op.seq;
        } else {
            tail.last_meido = Some((
                op.seq,
                op.set
                    .as_ref()
                    .and_then(EngineValue::as_int)
                    .map(|v| (v as u32) & 0x00ff_ffff),
            ));
        }
    }

    fn index_forget_copy(&mut self, op: &CopyOp) {
        if op.status == OpStatus::Executable {
            self.forget_snapshot_read(op.source_texture.as_ref(), op.seq);
        }
        decrement_layer_count(&mut self.copy_dest_counts, &op.dest);
    }

    fn index_forget_image(&mut self, op: &ImageOp) {
        if op.status == OpStatus::Executable {
            self.forget_snapshot_read(op.source_texture.as_ref(), op.seq);
        }
        let target = op.target.as_ref().unwrap_or(&op.source);
        decrement_layer_count(&mut self.image_target_counts, target);
        decrement_layer_count(&mut self.image_source_counts, &op.source);

        if let Some(tail) = self.layer_tail.get_mut(target) {
            if tail.last_meido.is_some_and(|(seq, _)| seq == op.seq) {
                tail.last_meido = None;
                tail.last_non_meido_seq = tail.last_non_meido_seq.max(op.seq);
            } else if op.action.is_meido() && target == &op.source {
                tail.last_non_meido_seq = tail.last_non_meido_seq.max(op.seq);
            }
        }
    }

    fn note_snapshot_read(&mut self, source_texture: Option<&TextureRef>, seq: u64) {
        let Some(TextureRef::Snapshot(id)) = source_texture else {
            return;
        };
        let seqs = self.snapshot_reads.entry(*id).or_default();

        match seqs.last_mut() {
            Some((last, count)) if *last == seq => *count += 1,
            Some((last, _)) if *last < seq => seqs.push((seq, 1)),
            Some(_) => {
                let index = seqs.partition_point(|(value, _)| *value < seq);
                match seqs.get_mut(index) {
                    Some((value, count)) if *value == seq => *count += 1,
                    _ => seqs.insert(index, (seq, 1)),
                }
            }
            None => seqs.push((seq, 1)),
        }
    }

    fn forget_snapshot_read(&mut self, source_texture: Option<&TextureRef>, seq: u64) {
        let Some(TextureRef::Snapshot(id)) = source_texture else {
            return;
        };
        let Some(seqs) = self.snapshot_reads.get_mut(id) else {
            return;
        };
        let index = seqs.partition_point(|(value, _)| *value < seq);
        let Some((value, count)) = seqs.get_mut(index) else {
            return;
        };
        if *value != seq {
            return;
        }
        *count -= 1;
        if *count == 0 {
            seqs.remove(index);
        }
        if seqs.is_empty() {
            self.snapshot_reads.remove(id);
        }
    }

    fn rebuild_log_indices(&mut self) {
        let image_log = std::mem::take(&mut self.image_log);
        let copy_log = std::mem::take(&mut self.copy_log);
        self.snapshot_reads.clear();
        self.image_target_counts.clear();
        self.copy_dest_counts.clear();
        self.layer_tail.clear();
        self.image_source_counts.clear();
        for op in &image_log {
            self.index_note_image(op);
        }
        for op in &copy_log {
            if op.status == OpStatus::Executable {
                self.note_snapshot_read(op.source_texture.as_ref(), op.seq);
            }
            *self.copy_dest_counts.entry(op.dest.clone()).or_insert(0) += 1;
        }
        self.image_log = image_log;
        self.copy_log = copy_log;
    }

    fn layer_surface_size(&self, id: &LayerId) -> Option<SizeU32> {
        let layer = &self.nodes.get(id)?.layer;
        if layer.is_group() {
            return Some(self.set_canvas_size(id, layer));
        }
        match &layer.texture {
            TextureRef::Asset(key) => self.asset_sizes.get(key).copied(),
            TextureRef::Snapshot(copy_id) => self.snapshot_display_size(*copy_id),
            TextureRef::Movie { asset, .. } => self.movie_metas.get(asset).map(|meta| SizeU32 {
                width: meta.width,
                height: meta.height,
            }),
            TextureRef::Offscreen(group) => self
                .nodes
                .get(group)
                .map(|node| self.set_canvas_size(group, &node.layer)),
            TextureRef::SolidBlack1x1 => layer.image_size().or(Some(SizeU32 {
                width: 1,
                height: 1,
            })),
            TextureRef::None => None,
        }
    }

    fn transition_covers_target(&self, op: &ImageOp) -> bool {
        let is_t2 = op.action == ImageAction::Other("transition2");
        let anchored_t1 =
            op.action == ImageAction::Other("transition") && (op.x.is_some() || op.y.is_some());
        if !is_t2 && !anchored_t1 {
            return false;
        }
        let target = op.target.as_ref().unwrap_or(&op.source);
        if target == &op.source
            || op.source2.as_ref() == Some(target)
            || op.source3.as_ref() == Some(target)
        {
            return false;
        }
        let Some(target_size) = self.layer_surface_size(target) else {
            return false;
        };
        if target_size.width == 0 || target_size.height == 0 {
            return false;
        }

        for old in &self.image_log {
            if old.action.is_scale() {
                let old_target = old.target.as_ref().unwrap_or(&old.source);
                if old_target == target || old_target == &op.source {
                    return false;
                }
            }
        }
        let Some(from_size) = self.layer_surface_size(&op.source) else {
            return false;
        };
        if from_size.width == 0 || from_size.height == 0 {
            return false;
        }
        let dx = op.x.map_or(0, |v| v.round() as i64);
        let dy = op.y.map_or(0, |v| v.round() as i64);
        let x_start = dx.max(0);
        let y_start = dy.max(0);
        let x_end = dx.saturating_add(i64::from(from_size.width));
        let y_end = dy.saturating_add(i64::from(from_size.height));
        x_start == 0
            && y_start == 0
            && x_end >= i64::from(target_size.width)
            && y_end >= i64::from(target_size.height)
    }

    fn supersede_image_op(&mut self, op: &ImageOp) {
        let anchored_transition =
            op.action == ImageAction::Other("transition") && (op.x.is_some() || op.y.is_some());
        let full_cover = self.transition_covers_target(op);
        let pure_write = op.action.is_scale()
            || matches!(
                op.action,
                ImageAction::Horizontal | ImageAction::Vertical | ImageAction::Other("mask_alpha")
            )
            || (op.action == ImageAction::Other("transition")
                && (!anchored_transition || full_cover))
            || (op.action == ImageAction::Other("transition2") && full_cover);
        if !pure_write {
            return;
        }

        let target = op.target.as_ref().unwrap_or(&op.source);

        let is_transition_family =
            matches!(op.action, ImageAction::Other("transition" | "transition2"));
        if target == &op.source && !is_transition_family {
            return;
        }

        let is_scale = op.action.is_scale();
        let Some(pos) = self.image_log.iter().rposition(|old| {
            old.action == op.action
                && old.target.as_ref().unwrap_or(&old.source) == target
                && (is_scale || old.source == op.source)
        }) else {
            return;
        };
        let later_seq = self.image_log[pos].seq;

        let read_later = self.image_log.iter().skip(pos + 1).any(|later| {
            let reads_target = &later.source == target
                || later.source2.as_ref() == Some(target)
                || later.source3.as_ref() == Some(target);
            if !reads_target {
                return false;
            }

            if is_transition_family && later.target.as_ref() == Some(target) {
                return false;
            }

            if is_transition_family && later.action.is_scale() {
                return false;
            }
            true
        }) || self.copy_log.iter().any(|copy| {
            copy.seq > later_seq && matches!(&copy.source, CopySource::Layer(id) if id == target)
        });
        if read_later {
            return;
        }
        let removed = self.image_log.remove(pos);
        self.index_forget_image(&removed);
        self.baked_images.borrow_mut().remove(target);
    }

    fn supersede_full_paint(&mut self, op: &ImageOp) {
        if !matches!(
            op.action,
            ImageAction::RectPaint | ImageAction::RectPaint2 | ImageAction::RectPaint3
        ) {
            return;
        }
        if op.x.is_some() || op.y.is_some() || op.x2.is_some() || op.y2.is_some() {
            return;
        }

        let target = op.target.as_ref().unwrap_or(&op.source);

        let repeated_full_paint = matches!(op.action, ImageAction::RectPaint3)
            && self.image_log.iter().any(|old| {
                old.action == op.action
                    && old.source == op.source
                    && old.target == op.target
                    && old.set == op.set
                    && old.set2 == op.set2
                    && old.set_str == op.set_str
                    && old.sx == op.sx
                    && old.sy == op.sy
            });
        if repeated_full_paint {
            let paint_seq = op.seq;
            let mut read_seqs: Vec<u64> = self
                .image_log
                .iter()
                .filter(|old| &old.source == target)
                .map(|old| old.seq)
                .chain(
                    self.copy_log
                        .iter()
                        .filter(
                            |copy| matches!(&copy.source, CopySource::Layer(id) if id == target),
                        )
                        .map(|copy| copy.seq),
                )
                .collect();
            read_seqs.sort_unstable();
            let mut dropped = 0usize;
            self.image_log.retain(|old| {
                let old_target = old.target.as_ref().unwrap_or(&old.source);
                if old_target != target || old.seq >= paint_seq {
                    return true;
                }

                let after = read_seqs.partition_point(|seq| *seq <= old.seq);
                if read_seqs.get(after).is_some_and(|seq| *seq < paint_seq) {
                    true
                } else {
                    dropped += 1;
                    false
                }
            });
            if dropped > 0 {
                self.image_log_dropped += dropped as u64;
                self.rebuild_log_indices();
            }
        }
        let same = |old: &ImageOp| {
            old.action == op.action
                && old.source == op.source
                && old.target == op.target
                && old.set == op.set
                && old.set2 == op.set2
                && old.set_str == op.set_str
                && old.sx == op.sx
                && old.sy == op.sy
        };

        let last_read = self
            .image_log
            .iter()
            .filter(|old| &old.source == target)
            .map(|old| old.seq)
            .chain(
                self.copy_log
                    .iter()
                    .filter(|copy| matches!(&copy.source, CopySource::Layer(id) if id == target))
                    .map(|copy| copy.seq),
            )
            .max();
        let before = self.image_log.len();
        match last_read {
            Some(cutoff) => {
                let keep = self
                    .image_log
                    .iter()
                    .filter(|old| same(old) && old.seq <= cutoff)
                    .map(|old| old.seq)
                    .max();
                let keep_seq = keep;
                self.image_log.retain(|old| {
                    if !same(old) {
                        return true;
                    }
                    match keep_seq {
                        Some(seq) => old.seq == seq,
                        None => false,
                    }
                });
            }
            None => self.image_log.retain(|old| !same(old)),
        }
        if self.image_log.len() != before {
            self.rebuild_log_indices();
        }
        self.baked_images.borrow_mut().remove(target);
    }

    fn arg_slot_missing(&mut self, command: &str, slot: u8) {
        self.push_diag(
            command,
            error::unimplemented(
                error::code::ARG_MISSING,
                format!("slot {slot} is not in `{command}`'s ysc argument table"),
            ),
        );
    }

    fn arg_type(&mut self, command: &str, name: &str, expected: &str, value: &Value) {
        self.push_diag(
            command,
            error::recoverable(
                error::code::ARG_TYPE,
                format!(
                    "argument `{name}` expects {expected}, got {}",
                    value.type_name()
                ),
            ),
        );
    }
}

fn viewport_to_size(v: Viewport) -> SizeU32 {
    SizeU32 {
        width: v.width,
        height: v.height,
    }
}

fn clamp_color(n: i64) -> u32 {
    n.clamp(0, 0x00ff_ffff) as u32
}

fn int_arg(v: &Value) -> Option<i64> {
    match v {
        Value::Int(i) => Some(*i),
        Value::Float(f) => Some(trunc_f64_to_i64(*f)),
        _ => None,
    }
}

fn trunc_f64_to_i64(f: f64) -> i64 {
    const TWO63: f64 = 9_223_372_036_854_775_808.0;
    if f.is_finite() && f < TWO63 && f >= -TWO63 {
        f as i64
    } else {
        i64::MIN
    }
}

fn note_at(existing: &mut error::FrameDiag, script: &str, pc: u32, cmd: &str) {
    if existing
        .at
        .iter()
        .any(|a| a.pc == pc && a.script == script && a.cmd.as_deref() == Some(cmd))
    {
        return;
    }
    existing.push_at(&error::DiagAt {
        script: script.to_string(),
        pc,
        cmd: Some(cmd.to_string()),
    });
}

const CGINFO_FLAG_ORDER: &[&str] = &[
    "EXIST", "E", "A", "T", "TID", "TA", "X", "Y", "Z", "MODE", "SX", "SY", "FX", "FY", "FBX",
    "FBY", "FEX", "FEY", "FEZ", "TEX", "ONMOUSE", "ONMOUSE2", "ONMOUSE3", "COLOR", "TRIM", "LINT",
    "LINT2", "MFILE",
];

fn single_flag<'a>(
    flags: &BTreeMap<&'a str, i64>,
    command: &str,
) -> Result<Option<(&'a str, i64)>, Diag> {
    if flags.len() > 1 {
        return Err(error::unimplemented(
            error::code::INFO_MULTI,
            format!(
                "{command} sets {} query fields at once; multi-field LET write-back order is not evidenced",
                flags.len()
            ),
        ));
    }
    Ok(flags.iter().next().map(|(k, v)| (*k, *v)))
}

fn arg_type_diag(command: &str, name: &str, expected: &str) -> Diag {
    error::recoverable(
        error::code::ARG_TYPE,
        format!("{command}[{name}] expects {expected}"),
    )
}

fn flag_value(v: &Value) -> bool {
    match v {
        Value::Int(i) => *i != 0,
        Value::Float(f) => *f != 0.0,
        Value::Str(b) => !b.is_empty(),
    }
}

fn find_value(params: &[(std::rc::Rc<str>, EngineValue, bool)], name: &str) -> Option<EngineValue> {
    params
        .iter()
        .find(|(n, _, _)| &**n == name)
        .map(|(_, v, _)| v.clone())
}

fn find_int(params: &[(std::rc::Rc<str>, EngineValue, bool)], name: &str) -> Option<i64> {
    find_value(params, name).and_then(|v| v.as_int())
}

fn find_f64(params: &[(std::rc::Rc<str>, EngineValue, bool)], name: &str) -> Option<f64> {
    find_value(params, name).and_then(|v| v.as_f64())
}

fn clamp_frame(frame: i64, frames: u32) -> u32 {
    if frames == 0 {
        return 0;
    }
    let max = i64::from(frames - 1);
    frame.clamp(0, max) as u32
}

fn display_key(key: &[u8]) -> String {
    LayerId::new(key.to_vec()).display()
}

fn find_str<'a>(
    params: &'a [(std::rc::Rc<str>, EngineValue, bool)],
    name: &str,
) -> Option<&'a [u8]> {
    params
        .iter()
        .find(|(n, _, _)| &**n == name)
        .and_then(|(_, v, _)| match v {
            EngineValue::Str(b) => Some(b.as_slice()),
            _ => None,
        })
}

fn flag(params: &[(std::rc::Rc<str>, EngineValue, bool)], name: &str) -> bool {
    find_value(params, name).is_some_and(|v| match v {
        EngineValue::Int(i) => i != 0,
        EngineValue::Float(f) => f != 0.0,
        EngineValue::Str(b) => !b.is_empty(),
    })
}

fn take_file(
    params: &[(std::rc::Rc<str>, EngineValue, bool)],
    diags: &mut Vec<Diag>,
) -> Option<TextureRef> {
    for (name, value, _offset) in params {
        if &**name != "FILE" {
            continue;
        }
        return match value {
            EngineValue::Str(b) if b.is_empty() => Some(TextureRef::SolidBlack1x1),
            EngineValue::Str(b) => Some(TextureRef::Asset(b.clone())),
            _ => {
                diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `FILE` expects a string",
                ));
                None
            }
        };
    }
    None
}

fn mark_param_unimplemented(layer: &mut Layer, reason: &'static str) {
    if matches!(layer.param_status, LayerStatus::Executable) {
        layer.param_status = LayerStatus::Unimplemented(reason);
        layer.refresh_status();
    }
}

fn copy_attributes(src: &Layer, dst: &mut Layer) {
    dst.alpha = src.alpha;
    dst.pending_alpha = src.pending_alpha;
    dst.pending_alpha_dirty = src.pending_alpha_dirty;
    dst.blend = src.blend;
    dst.visible = src.visible;
    dst.z = src.z;

    dst.alpha_aware = src.alpha_aware;
    dst.transform = src.transform.clone();
    dst.parts = src.parts.clone();
    dst.mask = src.mask.clone();
    dst.transition = src.transition.clone();
    dst.clip = src.clip;
    dst.extra = src.extra.clone();
    dst.texture_status = src.texture_status;
    dst.param_status = src.param_status;
    dst.refresh_status();
}

fn snapshot_region_display(
    size: SizeU32,
    region: CopyRegion,
) -> Option<(SizeU32, Option<(i64, i64)>)> {
    if matches!(region, CopyRegion::Full) {
        return Some((size, None));
    }
    if size.width == 0 || size.height == 0 {
        return Some((
            SizeU32 {
                width: 0,
                height: 0,
            },
            None,
        ));
    }
    let max_x = i64::from(size.width - 1);
    let max_y = i64::from(size.height - 1);
    let (x0, y0, x1, y1) = region.resolve(size.width, size.height);
    let x0 = x0.clamp(0, max_x);
    let y0 = y0.clamp(0, max_y);
    let x1 = x1.clamp(x0, max_x);
    let y1 = y1.clamp(y0, max_y);
    let width = u32::try_from(x1 - x0 + 1).ok()?;
    let height = u32::try_from(y1 - y0 + 1).ok()?;
    (width > 0 && height > 0).then_some((SizeU32 { width, height }, Some((x0, y0))))
}

#[derive(Clone, PartialEq)]
struct ImageResult {
    edit: ScaleEdit,
    source: TextureRef,
    result: CopyId,
}

#[derive(Clone, Copy, PartialEq)]
enum ScaleEdit {
    Scale {
        size: SizeU32,
        linear: bool,
        region: Option<[i32; 4]>,
    },
    Hundredths {
        size: SizeU32,
        region: [i64; 4],
    },
    Size4 {
        size: SizeU32,
        region: Option<[i32; 4]>,
    },
}

enum SurfaceEdit<'a> {
    PageClear,
    Meido(i64),
    Draw(&'a PixelPaint<'a>),
    Mask(&'a crate::FrozenSurface),
    Merge(&'a crate::FrozenSurface, crate::surface::merge::Blend),
    Scale(&'a LayerId, SizeU32, bool, Option<[i32; 4]>),

    ScaleHundredths(&'a LayerId, SizeU32, [i64; 4]),
    Size4(&'a LayerId, SizeU32, Option<[i32; 4]>),
    Rotation(&'a LayerId, i64, bool),
    Transform(crate::surface::PixelTransform),
    Repaint(crate::surface::Paint, Option<(i64, i64, i64, i64)>),
}

#[allow(clippy::too_many_arguments)]
fn rect_paint_precheck(
    node: Option<&Node>,
    set: &Option<EngineValue>,
    set2: &Option<EngineValue>,
    set_str: &Option<Vec<u8>>,
    sx: Option<f64>,
    sy: Option<f64>,
) -> Result<(), &'static str> {
    if set.as_ref().and_then(EngineValue::as_int).is_none() {
        return Err("gfx.imageop.set.missing");
    }
    if set2.is_some() {
        return Err("gfx.imageop.set2.unsupported");
    }
    if set_str.is_some() {
        return Err("gfx.imageop.setstr.unsupported");
    }
    if sx.is_some() || sy.is_some() {
        return Err("gfx.imageop.sx.unsupported");
    }

    let node = node.ok_or("gfx.imageop.target.unsupported")?;
    match &node.layer.texture {
        TextureRef::Asset(_)
        | TextureRef::SolidBlack1x1
        | TextureRef::Snapshot(_)
        | TextureRef::Movie { .. } => {}
        TextureRef::Offscreen(_) => return Err("gfx.imageop.target.group"),
        TextureRef::None => return Err("gfx.imageop.texture.none"),
    }

    if node.layer.texture_status != LayerStatus::Executable {
        return Err("gfx.imageop.target.unsupported");
    }
    Ok(())
}

static IMAGE_ACTIONS: &[(&str, ImageAction)] = &[
    ("RECTPAINT", ImageAction::RectPaint),
    ("RECTPAINT2", ImageAction::RectPaint2),
    ("RECTPAINT3", ImageAction::RectPaint3),
    ("TEXT", ImageAction::Text),
    ("SIZE", ImageAction::SizeNearest),
    ("SIZE2", ImageAction::SizeBilinear),
    ("SIZE3", ImageAction::Other("size3")),
    ("SIZE4", ImageAction::Other("size4")),
    ("SIZE5", ImageAction::Other("size5")),
    ("ROTATION", ImageAction::Rotation),
    ("ROTATION2", ImageAction::Other("rotation2")),
    ("RESIZE", ImageAction::Resize),
    ("TRIM", ImageAction::Trim),
    ("MERGE", ImageAction::Merge),
    ("MERGE2", ImageAction::Merge2),
    ("TRANSITION", ImageAction::Other("transition")),
    ("TRANSITION2", ImageAction::Other("transition2")),
    ("XOR", ImageAction::Other("xor")),
    ("AND", ImageAction::Other("and")),
    ("SAIDO", ImageAction::Other("saido")),
    ("MEIDO", ImageAction::Other("meido")),
    ("SEPIA", ImageAction::Other("sepia")),
    ("AKARUSA", ImageAction::Other("akarusa")),
    ("MONO", ImageAction::Other("mono")),
    ("VERTICAL", ImageAction::Vertical),
    ("HORIZONTAL", ImageAction::Horizontal),
    ("MOSAIC", ImageAction::Other("mosaic")),
    ("BLUR", ImageAction::Other("blur")),
    ("BLUR2", ImageAction::Other("blur2")),
    ("BLUR3", ImageAction::Other("blur3")),
    ("BLUR4", ImageAction::Other("blur4")),
    ("BLUR5", ImageAction::Other("blur5")),
    ("BLUR6", ImageAction::Other("blur6")),
    ("DIFFUSION", ImageAction::Other("diffusion")),
    ("REVERSE", ImageAction::Reverse),
    ("WHIRLPOOL", ImageAction::Other("whirlpool")),
    ("RASTER", ImageAction::Other("raster")),
    ("RASTER2", ImageAction::Other("raster2")),
    ("RASTER3", ImageAction::Other("raster3")),
];

fn region_covers_whole(
    size: Option<SizeU32>,
    x: Option<f64>,
    y: Option<f64>,
    x2: Option<f64>,
    y2: Option<f64>,
) -> bool {
    match size {
        None => [x, y, x2, y2].iter().all(Option::is_none),
        Some(size) => {
            let last = |v: u32| f64::from(v.saturating_sub(1));
            x.map_or(true, |v| v.round() <= 0.0)
                && y.map_or(true, |v| v.round() <= 0.0)
                && x2.map_or(true, |v| v.round() >= last(size.width))
                && y2.map_or(true, |v| v.round() >= last(size.height))
        }
    }
}

fn paint_flag(action: &ImageAction, set: Option<&EngineValue>, whole_layer: bool) -> Option<bool> {
    let alpha = set.and_then(EngineValue::as_int);
    match action {
        ImageAction::RectPaint3 => Some(true),
        ImageAction::RectPaint2 if alpha == Some(255) => Some(!whole_layer),
        ImageAction::RectPaint2 => Some(true),

        ImageAction::Other("transition" | "transition2") => Some(true),
        _ if action.is_resize() => Some(true),
        _ => None,
    }
}

fn value_truthy(v: &EngineValue) -> bool {
    match v {
        EngineValue::Int(i) => *i != 0,
        EngineValue::Float(f) => *f != 0.0,
        EngineValue::Str(b) => !b.is_empty(),
    }
}

fn active_params(params: &[(std::rc::Rc<str>, EngineValue, bool)]) -> BTreeSet<&str> {
    params
        .iter()
        .filter(|(_, v, _)| value_truthy(v))
        .map(|(n, _, _)| &**n)
        .collect()
}

static CGACT_PRIORITY: &[&str] = &[
    "SIZE",
    "SIZE2",
    "SIZE3",
    "SIZE4",
    "SIZE5",
    "ROTATION",
    "ROTATION2",
    "SAIDO",
    "MEIDO",
    "SEPIA",
    "AKARUSA",
    "MONO",
    "VERTICAL",
    "HORIZONTAL",
    "MOSAIC",
    "BLUR",
    "BLUR2",
    "BLUR3",
    "BLUR4",
    "BLUR5",
    "BLUR6",
    "DIFFUSION",
    "RASTER",
    "RASTER2",
    "RASTER3",
    "WHIRLPOOL",
    "REVERSE",
    "RECTPAINT",
    "RECTPAINT2",
    "RECTPAINT3",
    "TEXT",
    "MERGE",
    "MERGE2",
    "TRANSITION",
    "TRANSITION2",
    "XOR",
    "AND",
    "TRIM",
    "RESIZE",
    "COPY",
    "COPY2",
    "SWAP",
    "SWAP2",
    "TEXCOPY",
    "TEXSSCOPY",
];

fn selected_cgact_action(params: &[(std::rc::Rc<str>, EngineValue, bool)]) -> Option<&'static str> {
    let active = active_params(params);
    CGACT_PRIORITY
        .iter()
        .find(|name| active.contains(**name))
        .copied()
}

fn image_action(name: &str) -> Option<ImageAction> {
    IMAGE_ACTIONS
        .iter()
        .find(|(candidate, _)| *candidate == name)
        .map(|(_, action)| action.clone())
}

fn affine_slot<'a>(a: &'a mut crate::layer::Affine, name: &str) -> Option<&'a mut f64> {
    Some(match name {
        "FBX" => &mut a.bx,
        "FBY" => &mut a.by,
        "FCX" => &mut a.cx,
        "FCY" => &mut a.cy,
        "FEX" => &mut a.ex,
        "FEY" => &mut a.ey,
        "FEZ" => &mut a.ez,
        "FRX" => &mut a.rx,
        "FRY" => &mut a.ry,
        "FRZ" => &mut a.rz,
        _ => return None,
    })
}

fn text_glyph_from_draw(draw: &yu_rt::text::TextGlyphDraw) -> TextGlyph {
    let mut bytes = smallvec::SmallVec::new();
    bytes.extend_from_slice(&draw.bytes);
    TextGlyph {
        bytes,
        codec: draw.codec,
        full: draw.full,
        x: draw.x,
        y: draw.y,
        width: draw.width,
        height: draw.height,
        style: TextGlyphStyle {
            fg: draw.style.fg,
            bg: draw.style.bg,
            antialias: draw.style.antialias,
            gradation: draw.style.gradation,
            bold: draw.style.bold,
        },
        draw_mode: draw.draw_mode,
        bno: draw.bno,
    }
}

fn compound_int(old: i64, rhs: i64, op: u8) -> i64 {
    match op {
        3 => old.wrapping_mul(rhs),
        4 if rhs == 0 => old,
        4 => old.wrapping_div(rhs),
        _ => rhs,
    }
}

fn compound_float(old: f64, rhs: f64, op: u8) -> f64 {
    match op {
        3 => old * rhs,
        4 if rhs == 0.0 => old,
        4 => old / rhs,
        _ => rhs,
    }
}

fn compound_cg_value(layer: &Layer, name: &str, rhs: &EngineValue, op: u8) -> EngineValue {
    let int_rhs = || match rhs {
        EngineValue::Int(n) => Some(*n),
        EngineValue::Float(f) => Some(trunc_f64_to_i64(*f)),
        EngineValue::Str(_) => None,
    };
    let float_rhs = || match rhs {
        EngineValue::Int(n) => Some(*n as f64),
        EngineValue::Float(f) => Some(*f),
        EngineValue::Str(_) => None,
    };
    let transition = layer.transition.as_ref();
    let affine = &layer.transform.affine;
    match name {
        "E" => int_rhs().map(|n| EngineValue::Int(compound_int(i64::from(layer.visible), n, op))),
        "A" => int_rhs().map(|n| EngineValue::Int(compound_int(i64::from(layer.alpha), n, op))),
        "X" => int_rhs()
            .map(|n| EngineValue::Int(compound_int(trunc_f64_to_i64(layer.transform.x), n, op))),
        "Y" => int_rhs()
            .map(|n| EngineValue::Int(compound_int(trunc_f64_to_i64(layer.transform.y), n, op))),
        "Z" => int_rhs().map(|n| EngineValue::Int(compound_int(layer.z, n, op))),
        "SX" | "SY" => int_rhs().map(|n| {
            let size = layer.image_size().unwrap_or(SizeU32 {
                width: 0,
                height: 0,
            });
            let old = if name == "SX" {
                size.width
            } else {
                size.height
            };
            EngineValue::Int(compound_int(i64::from(old), n, op))
        }),
        "TEX" => int_rhs().map(|n| EngineValue::Int(compound_int(layer.tex, n, op))),
        "MODE" => {
            int_rhs().map(|n| EngineValue::Int(compound_int(i64::from(layer.blend.code()), n, op)))
        }
        "T" | "TA" => int_rhs().map(|n| {
            let old = transition.map_or(0, |t| if name == "T" { t.t } else { t.ta });
            EngineValue::Int(compound_int(i64::from(old), n, op))
        }),
        "TIDNO" => int_rhs().map(|n| {
            let old = transition.and_then(|t| t.tid_no).unwrap_or(0);
            EngineValue::Int(compound_int(old, n, op))
        }),
        "FX" => float_rhs()
            .map(|n| EngineValue::Float(compound_float(layer.transform.x, n / 100.0, op) * 100.0)),
        "FY" => float_rhs()
            .map(|n| EngineValue::Float(compound_float(layer.transform.y, n / 100.0, op) * 100.0)),
        "FBX" | "FBY" | "FCX" | "FCY" | "FEX" | "FEY" | "FEZ" | "FRX" | "FRY" | "FRZ" => {
            float_rhs().map(|n| {
                let old = match name {
                    "FBX" => affine.bx,
                    "FBY" => affine.by,
                    "FCX" => affine.cx,
                    "FCY" => affine.cy,
                    "FEX" => affine.ex,
                    "FEY" => affine.ey,
                    "FEZ" => affine.ez,
                    "FRX" => affine.rx,
                    "FRY" => affine.ry,
                    _ => affine.rz,
                };
                EngineValue::Float(compound_float(old, n, op))
            })
        }
        "FSD" => int_rhs().map(|n| EngineValue::Int(compound_int(i64::from(affine.sd), n, op))),
        "FMD" => int_rhs().map(|n| EngineValue::Int(compound_int(i64::from(affine.md), n, op))),
        "FQU" => int_rhs().map(|n| EngineValue::Int(compound_int(i64::from(affine.qu), n, op))),
        "F" => int_rhs().map(|n| EngineValue::Int(compound_int(i64::from(affine.flags), n, op))),
        _ => int_rhs().map(|n| {
            let old = layer
                .extra
                .get(name)
                .and_then(EngineValue::as_int)
                .unwrap_or(0);
            EngineValue::Int(compound_int(old, n, op))
        }),
    }
    .unwrap_or_else(|| rhs.clone())
}

fn apply_layer_params(
    layer: &mut Layer,
    params: &[(std::rc::Rc<str>, EngineValue, bool)],
    compound: &[(std::rc::Rc<str>, u8)],
    is_group: bool,
    copy_rect: Option<Option<SizeU32>>,
) -> Vec<Diag> {
    let mut diags = Vec::new();

    layer.param_status = LayerStatus::Executable;
    let mut sx: Option<i64> = None;
    let mut sy: Option<i64> = None;

    let kw_int = |v: &EngineValue| -> Option<i64> {
        match v {
            EngineValue::Int(i) => Some(*i),
            EngineValue::Float(f) => Some(trunc_f64_to_i64(*f)),
            EngineValue::Str(_) => None,
        }
    };

    let mut affine_touched = false;

    let effect_fields_before = layer.transform.affine.has_unimplemented_effect_fields();
    for (name, value, offset) in params {
        let op = compound
            .iter()
            .find_map(|(candidate, op)| (candidate == name).then_some(*op))
            .unwrap_or(0);
        let computed = (op >= 3).then(|| compound_cg_value(layer, name, value, op));
        let value = computed.as_ref().unwrap_or(value);
        let offset = if op >= 3 { &false } else { offset };
        match &**name {
            "FILE" | "ID" | "IDNO" => {}
            "E" => match kw_int(value) {
                Some(n) => layer.set_pending_visible(n != 0),
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `E` expects an integer",
                )),
            },
            "A" => match kw_int(value) {
                Some(n) => layer.set_pending_alpha(n, *offset),
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `A` expects an integer",
                )),
            },

            "X" => match kw_int(value) {
                Some(n) => {
                    let v = n as f64;
                    layer.transform.x = if *offset { layer.transform.x + v } else { v };
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `X` expects a number",
                )),
            },
            "Y" => match kw_int(value) {
                Some(n) => {
                    let v = n as f64;
                    layer.transform.y = if *offset { layer.transform.y + v } else { v };
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `Y` expects a number",
                )),
            },
            "Z" => match kw_int(value) {
                Some(n) => {
                    layer.z = if *offset { layer.z + n } else { n };
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `Z` expects a number",
                )),
            },
            "SX" => sx = kw_int(value),
            "SY" => sy = kw_int(value),

            "TEX" => match kw_int(value) {
                Some(n) => {
                    layer
                        .extra
                        .insert(std::rc::Rc::from("TEX"), EngineValue::Int(n));
                    layer.tex = n;
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `TEX` expects an integer",
                )),
            },
            "MODE" => match kw_int(value) {
                Some(n) => match BlendMode::from_code(n) {
                    Some(m) => {
                        layer.blend = m;
                        match m.confidence() {
                            BlendConfidence::Confirmed | BlendConfidence::Likely => {}

                            BlendConfidence::Unsupported => {}
                            BlendConfidence::Unverified => {
                                mark_param_unimplemented(layer, "gfx.blend.unverified");
                                diags.push(error::unimplemented(
                                    error::code::BLEND_UNVERIFIED,
                                    format!("MODE={n} ({}) fixed-pipeline state is evidenced; semantics not cross-checked", m.name()),
                                ));
                            }
                            BlendConfidence::Unimplemented => {
                                mark_param_unimplemented(layer, "gfx.blend.unsupported");
                                diags.push(error::unimplemented(
                                    error::code::BLEND_UNSUPPORTED,
                                    format!("MODE={n} ({}) shader path is not evidenced", m.name()),
                                ));
                            }
                        }
                    }
                    None => {
                        layer
                            .extra
                            .insert(std::rc::Rc::from("MODE"), EngineValue::Int(n));
                        mark_param_unimplemented(layer, "gfx.blend.unsupported");
                        diags.push(error::unimplemented(
                            error::code::BLEND_UNSUPPORTED,
                            format!("MODE={n} outside the manual's 0..18"),
                        ));
                    }
                },
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `MODE` expects an integer",
                )),
            },
            "T" | "TA" => {
                let Some(n) = kw_int(value) else {
                    diags.push(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("argument `{name}` expects an integer"),
                    ));
                    continue;
                };
                let Ok(v) = i16::try_from(n) else {
                    diags.push(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("argument `{name}={n}` exceeds the s16 storage range"),
                    ));
                    continue;
                };
                let t = layer.transition.get_or_insert_with(Transition::default);
                if &**name == "T" {
                    t.t = v;
                } else {
                    t.ta = v;
                }
            }

            "TIDNO" => match kw_int(value) {
                Some(n) => {
                    let t = layer.transition.get_or_insert_with(Transition::default);
                    t.tid_no = Some(n);
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `TIDNO` expects an integer",
                )),
            },
            "TID" => match value.as_bytes() {
                Some([]) => {
                    let t = layer.transition.get_or_insert_with(Transition::default);
                    t.tid = None;
                    t.tid_raw = Some(Vec::new());
                    t.tid_no = None;
                }
                Some(b) => {
                    let t = layer.transition.get_or_insert_with(Transition::default);
                    t.tid_raw = Some(b.to_vec());
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `TID` expects a string",
                )),
            },
            "MID" => match value.as_bytes() {
                Some([]) => layer.mask = None,
                Some(b) => {
                    layer.mask = Some(path::normalize(b, None, false).path);
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `MID` expects a string",
                )),
            },

            "RID" => {
                layer.extra.insert(std::rc::Rc::clone(name), value.clone());
                mark_param_unimplemented(layer, "gfx.image.rid.unsupported");
                diags.push(error::unimplemented(
                    error::code::IMAGE_RID_UNSUPPORTED,
                    "the `RID` resource-map image path is not implemented (no resource provider)",
                ));
            }

            "LINT" | "LINT2" | "REMALLOC" => {
                layer.extra.insert(std::rc::Rc::clone(name), value.clone());
            }

            "TSX" | "TSY" | "MFILE" | "CASH" => {
                layer.extra.insert(std::rc::Rc::clone(name), value.clone());
            }

            "DXDRAW" => {
                layer.extra.insert(std::rc::Rc::clone(name), value.clone());
            }

            "MIPMAP" | "DXBUF" => {
                layer.extra.insert(std::rc::Rc::clone(name), value.clone());
            }

            "FX" => match kw_int(value) {
                Some(n) => {
                    affine_touched = true;
                    let v = n as f64 / 100.0;
                    layer.transform.x = if *offset { layer.transform.x + v } else { v }
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `FX` expects a number",
                )),
            },
            "FY" => match kw_int(value) {
                Some(n) => {
                    affine_touched = true;
                    let v = n as f64 / 100.0;
                    layer.transform.y = if *offset { layer.transform.y + v } else { v }
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `FY` expects a number",
                )),
            },

            "FBX" | "FBY" | "FCX" | "FCY" | "FEX" | "FEY" | "FEZ" | "FRX" | "FRY" | "FRZ" => {
                let Some(v) = kw_int(value).map(|n| n as f64) else {
                    diags.push(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("argument `{name}` expects a number"),
                    ));
                    continue;
                };
                let Some(slot) = affine_slot(&mut layer.transform.affine, name) else {
                    diags.push(error::recoverable(
                        error::code::PARAM_NONVISUAL,
                        format!("argument `{name}` has no matching affine field"),
                    ));
                    continue;
                };
                affine_touched = true;
                *slot = if *offset { *slot + v } else { v };
            }
            "FSD" | "FMD" | "FQU" | "F" => {
                let Some(n) = kw_int(value) else {
                    diags.push(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("argument `{name}` expects an integer"),
                    ));
                    continue;
                };

                affine_touched = true;
                let a = &mut layer.transform.affine;
                match &**name {
                    "FSD" => {
                        let v = n as i32;
                        a.sd = if *offset { a.sd.wrapping_add(v) } else { v };
                    }
                    "FMD" => {
                        let v = n as i32;
                        a.md = if *offset { a.md.wrapping_add(v) } else { v };
                    }

                    "FQU" => a.qu = n as i8,
                    _ => {
                        let v = n as i16;
                        a.flags = if *offset { a.flags.wrapping_add(v) } else { v };
                    }
                }
            }

            "FID" => {
                layer.extra.insert(std::rc::Rc::clone(name), value.clone());
            }
            other => {
                layer.extra.insert(std::rc::Rc::from(other), value.clone());
                diags.push(error::unimplemented(
                    error::code::PARAM_NONVISUAL,
                    format!("argument `{other}` kept as-is; visual semantics unclassified"),
                ));
            }
        }
    }

    if let Some(t) = &mut layer.transition {
        if let Some(raw) = &t.tid_raw {
            t.tid = if raw.is_empty() {
                None
            } else {
                Some(path::normalize(raw, t.tid_no, false).path)
            };
        }
    }

    if layer.extra.contains_key("MODE") {
        mark_param_unimplemented(layer, "gfx.blend.unsupported");
    } else {
        match layer.blend.confidence() {
            BlendConfidence::Unverified => mark_param_unimplemented(layer, "gfx.blend.unverified"),
            BlendConfidence::Unimplemented => {
                mark_param_unimplemented(layer, "gfx.blend.unsupported")
            }
            _ => {}
        }
    }

    if affine_touched
        && !effect_fields_before
        && layer.transform.affine.has_unimplemented_effect_fields()
    {
        diags.push(error::recoverable(
            error::code::AFFINE_EFFECT_UNVERIFIED,
            "affine geometry is implemented; this layer carries main-window/filter fields (rz/ex/ey/sd/md/F), so ordinary draws are no-ops",
        ));
    }
    if layer.mask.is_some() {}

    if is_group {
        let current = layer.group_size();
        let sx = sx.or(current.map(|s| i64::from(s.width)));
        let sy = sy.or(current.map(|s| i64::from(s.height)));
        if let (Some(sx), Some(sy)) = (sx, sy) {
            match (u32::try_from(sx), u32::try_from(sy)) {
                (Ok(w), Ok(h)) => {
                    layer.kind = LayerKind::Group {
                        size: Some(SizeU32 {
                            width: w,
                            height: h,
                        }),
                    };
                }
                _ => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    format!("layer group SX={sx} SY={sy} exceeds u32"),
                )),
            }
        }
    } else {
        if let Some(v) = sx {
            layer
                .extra
                .insert(std::rc::Rc::from("SX"), EngineValue::Int(v));
        }
        if let Some(v) = sy {
            layer
                .extra
                .insert(std::rc::Rc::from("SY"), EngineValue::Int(v));
        }

        let current = if sx.is_some() || sy.is_some() {
            copy_rect.unwrap_or_else(|| layer.image_size())
        } else {
            None
        };
        let w = sx.or_else(|| current.map(|s| i64::from(s.width)));
        let h = sy.or_else(|| current.map(|s| i64::from(s.height)));
        match (w, h) {
            (Some(w), Some(h)) => match (u32::try_from(w), u32::try_from(h)) {
                (Ok(w), Ok(h)) => {
                    layer.kind = LayerKind::Image {
                        size: Some(SizeU32 {
                            width: w,
                            height: h,
                        }),
                    };

                    layer.display_rect = None;
                }
                _ => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    format!("image layer SX={w} SY={h} exceeds u32"),
                )),
            },
            (Some(w), None) | (None, Some(w)) => {
                let other = 1i64;
                let (w, h) = if h.is_none() { (w, other) } else { (other, w) };
                match (u32::try_from(w), u32::try_from(h)) {
                    (Ok(w), Ok(h)) => {
                        layer.kind = LayerKind::Image {
                            size: Some(SizeU32 {
                                width: w,
                                height: h,
                            }),
                        };

                        layer.display_rect = None;
                        diags.push(error::recoverable(
                            error::code::IMAGE_SIZE_UNSUPPORTED,
                            "image layer given only one of SX/SY: the missing axis defaults to 1 per the engine layer constructor",
                        ));
                    }
                    _ => diags.push(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("image layer SX={w} SY={h} exceeds u32"),
                    )),
                }
            }
            (None, None) => {}
        }
    }
    layer.refresh_status();
    diags
}

fn text_layer_path(raw: &[u8]) -> LayerId {
    if raw.is_empty() {
        return LayerId::new(Vec::new());
    }
    crate::path::normalize(raw, None, raw.ends_with(b"/")).path
}

#[cfg(test)]
mod snapshot_index_tests {
    use super::*;
    use yu_rt::tables::YscmTable;

    fn state() -> GfxState {
        let table = yu_format::yscm::CommandTable {
            version: 495,
            commands: Vec::new(),
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        };
        let params = ParamTable::new(YscmTable::from_format(table).unwrap());
        GfxState::new(params, GfxConfig::new(Viewport::new(1024, 768)))
    }

    fn snapshot_image_op(seq: u64, source: &LayerId, snapshot: CopyId) -> ImageOp {
        ImageOp {
            seq,
            source: source.clone(),
            source2: None,
            source3: None,
            target: None,
            source_texture: Some(TextureRef::Snapshot(snapshot)),
            target_base: None,
            texts: Vec::new(),
            texts_signature: 0,
            action: ImageAction::Merge,
            set: None,
            set2: None,
            set_str: None,
            sx: None,
            sy: None,
            x: None,
            y: None,
            x2: None,
            y2: None,
            region_from_fixed: false,
            alpha_aware: false,
            source_alpha: 256,
            target_alpha: 256,
            resize_base: None,
            status: OpStatus::Executable,
        }
    }

    #[test]
    fn image_log_compaction_is_explicit_per_state_config() {
        fn remaining(compact: bool) -> usize {
            let mut state = state();
            state.config.compact_image_log = compact;
            let source = LayerId::new(b"src");
            state.create_image(&source, TextureRef::SolidBlack1x1, None);
            state
                .baked_images
                .borrow_mut()
                .insert(source.clone(), (TextureRef::SolidBlack1x1, 256, 1));
            for _ in 0..4_096 {
                let op = snapshot_image_op(1, &source, CopyId(1));
                state.push_image_log(op);
            }
            state.on_event(&VmEvent::FrameStart { frame: 60 });
            state.image_log.len()
        }

        assert_eq!(remaining(false), 4_096);
        assert_eq!(remaining(true), 0);
    }

    #[test]
    fn replacing_copy_keeps_readers_and_releases_unreferenced_metadata() {
        let mut state = state();
        let source = LayerId::new(b"src");
        let dest = LayerId::new(b"dest");
        let other = LayerId::new(b"other");
        state.create_image(&source, TextureRef::SolidBlack1x1, None);
        let copy = |state: &mut GfxState, from: &LayerId, to: &LayerId| {
            state.cgact_copy(CopyKind::Copy2, from, to, None, None, None, None);
            state.copy_log.last().unwrap().id
        };
        let first = copy(&mut state, &source, &dest);
        state.baked_copies.borrow_mut().insert(first);
        let next = copy(&mut state, &source, &dest);
        assert_eq!(state.copy_dest_counts[&dest], 1);
        assert!(!state.snapshot_regions.contains_key(&first));
        assert!(!state.baked_copies.borrow().contains(&first));
        assert!(state.snapshot_regions.contains_key(&next));
        copy(&mut state, &dest, &other);
        copy(&mut state, &source, &dest);
        assert_eq!(state.copy_dest_counts[&dest], 2);
        assert!(state.lookup_copy(next).is_some());
        assert!(state.snapshot_reads.contains_key(&next));
        copy(&mut state, &source, &other);
        assert!(!state.snapshot_reads.contains_key(&next));
        copy(&mut state, &source, &dest);
        assert_eq!(state.copy_dest_counts[&dest], 1);
        assert!(state.lookup_copy(next).is_none());
        let stale = state.copy_log.last().unwrap().id;
        state.set_layer_asset(
            &dest,
            b"replacement".to_vec(),
            SizeU32 {
                width: 4,
                height: 4,
            },
        );
        copy(&mut state, &source, &dest);
        assert_eq!(state.copy_dest_counts[&dest], 1);
        assert!(state.lookup_copy(stale).is_none());
        assert!(!state.snapshot_regions.contains_key(&stale));
        let _ = state.snapshot_readers();
    }

    #[test]
    fn cgend_prunes_logs_once_at_frame_end() {
        let mut state = state();
        let path = LayerId::new(b"tmp".to_vec());
        state.create_image(&path, TextureRef::SolidBlack1x1, None);
        state.push_image_log(snapshot_image_op(10, &path, CopyId(9)));
        assert_eq!(state.image_log.len(), 1);

        let removed = state.remove_subtree(&path);
        state.pending_removed.extend(removed.iter().cloned());
        assert_eq!(state.image_log.len(), 1, "no log trimming at command time");
        state.on_event(&yu_rt::event::VmEvent::FrameEnd { frame: 11 });
        assert!(
            state.image_log.is_empty(),
            "FrameEnd trims all of the frame's deletions at once"
        );
    }

    #[test]
    fn recreated_layer_is_not_pruned_by_pending_removal() {
        let mut state = state();
        let path = LayerId::new(b"tmp".to_vec());
        state.create_image(&path, TextureRef::SolidBlack1x1, None);
        let removed = state.remove_subtree(&path);
        state.pending_removed.extend(removed.iter().cloned());

        state.create_image(&path, TextureRef::SolidBlack1x1, None);
        state.push_image_log(snapshot_image_op(20, &path, CopyId(19)));
        state.on_event(&yu_rt::event::VmEvent::FrameEnd { frame: 21 });
        assert_eq!(
            state.image_log.len(),
            1,
            "image-op entries of rebuilt layers must be kept"
        );
    }

    #[test]
    fn file_reset_forgets_cross_layer_ops_and_preserves_immutable_sources() {
        let mut state = state();
        let dest = LayerId::new(b"dest".to_vec());
        let target = LayerId::new(b"target".to_vec());
        let mut mutable = snapshot_image_op(10, &dest, CopyId(1));
        mutable.target = Some(target.clone());
        mutable.source_texture = None;
        state.push_image_log(mutable);
        let mut immutable = snapshot_image_op(11, &dest, CopyId(2));
        immutable.target = Some(target.clone());
        immutable.source_texture = Some(TextureRef::Asset(b"asset.png".to_vec()));
        state.push_image_log(immutable);

        state.prune_rebound_image_ops(&dest, true);

        assert_eq!(state.image_log.len(), 1);
        assert_eq!(state.image_target_counts.get(&target), Some(&1));
        assert_eq!(
            state.image_log[0].source_texture,
            Some(TextureRef::Asset(b"asset.png".to_vec()))
        );
    }

    #[test]
    fn recreated_temporary_layer_keeps_old_immutable_cross_layer_merge() {
        let mut state = state();
        let source = LayerId::new(b"tmp".to_vec());
        let target = LayerId::new(b"target".to_vec());
        let mut immutable = snapshot_image_op(10, &source, CopyId(1));
        immutable.target = Some(target.clone());
        immutable.source_texture = Some(TextureRef::Asset(b"asset.png".to_vec()));
        state.push_image_log(immutable);
        let mut mutable = snapshot_image_op(11, &source, CopyId(2));
        mutable.target = Some(target);
        mutable.source_texture = None;
        state.push_image_log(mutable);
        state.frame_start_seq = 100;

        state.create_image(&source, TextureRef::SolidBlack1x1, None);

        assert_eq!(state.image_log.len(), 1);
        assert_eq!(state.image_log[0].seq, 10);
        assert_eq!(state.image_target_counts.len(), 1);
    }

    #[test]
    fn absent_cgend_diagnostic_dedupes_across_different_layer_names() {
        let mut state = state();
        state.cgend_names = vec![Some(std::rc::Rc::from("ID"))];
        for id in [b"MISSING_A".as_slice(), b"MISSING_B".as_slice()] {
            state.apply_cgend(&[ArgValue::new(0, Value::Str(id.to_vec()))]);
        }
        let frame = state.frame();
        let diagnostics: Vec<_> = frame
            .diagnostics
            .iter()
            .filter(|diag| diag.code == error::code::LAYER_ALREADY_ABSENT)
            .collect();
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(
            diagnostics[0].detail,
            "deleting layer that never existed (idempotent no-op)"
        );
    }

    #[test]
    fn cross_layer_scale_freezes_hidden_source_text_at_command_time() {
        let mut state = state();
        let source = LayerId::new(b":/W0/BUF".to_vec());
        let dst = LayerId::new(b":/W0/DST".to_vec());
        state.create_image(
            &source,
            TextureRef::SolidBlack1x1,
            Some(SizeU32 {
                width: 64,
                height: 24,
            }),
        );
        Arc::make_mut(&mut state.nodes.get_mut(&source).unwrap().layer).visible = false;
        let draw = TextDraw {
            target: source.clone(),
            bytes: b"A".to_vec(),
            codec: yu_format::Codec::Cp932,
            x: 0,
            y: 0,
            style: TextStyle::default(),
            set: 0,
            bno: None,
            image: None,
        };
        state.push_text_draw(&source, draw.clone());
        state.cgact_image(
            "SIZE",
            ImageAction::SizeBilinear,
            &source,
            Some(dst),
            None,
            None,
            None,
            Some(64.0),
            Some(24.0),
            None,
            None,
            None,
            None,
            false,
        );
        state.clear_layer_texts(&source);
        let image = state.image_log.last().unwrap();
        assert_eq!(image.texts, [draw]);
        assert_ne!(image.texts_signature, 0);
    }

    #[test]
    fn repeated_cross_scale_reuse_follows_the_input_texture_not_a_buffer_address() {
        let mut state = state();
        let assets = crate::ResidentAssets::default();
        // The store keeps the decoded files alive; the state only holds weak references.
        let mut store = Vec::new();
        let publish =
            |store: &mut Vec<std::rc::Rc<crate::surface::Texture>>, name: &[u8], base: u8| {
                let key: std::rc::Rc<[u8]> = std::rc::Rc::from(name);
                let pixels = std::rc::Rc::new(crate::surface::Texture {
                    width: 4,
                    height: 2,
                    rgba: (0..8u8)
                        .flat_map(|n| [base.wrapping_add(n * 3), n, 255 - n, 255])
                        .collect(),
                });
                assets.publish(key.clone(), &pixels);
                store.push(pixels);
                key.to_vec()
            };
        let a = LayerId::new(b":/W0/A".to_vec());
        let b = LayerId::new(b":/W0/B".to_vec());
        let c = LayerId::new(b":/W0/C".to_vec());
        let d = LayerId::new(b":/W0/D".to_vec());
        for (layer, name, base) in [(&a, b"a.png".as_slice(), 0), (&d, b"d.png".as_slice(), 40)] {
            state.create_image(
                layer,
                TextureRef::Asset(publish(&mut store, name, base)),
                Some(SizeU32 {
                    width: 4,
                    height: 2,
                }),
            );
        }
        state.set_resident_assets(assets);
        // C is a frozen copy of A: the SIZE2 input is a frozen version with its own buffer.
        state.cgact_copy(CopyKind::Copy2, &a, &c, None, None, None, None);
        let clean = |state: &GfxState| {
            assert!(
                state
                    .diagnostics()
                    .iter()
                    .all(|diag| matches!(diag.severity, "Info" | "Verbose")),
                "{:?}",
                state.diagnostics()
            );
        };
        let size2 = |state: &mut GfxState, input: &LayerId| {
            state.cgact_image(
                "SIZE2",
                ImageAction::SizeBilinear,
                input,
                Some(b.clone()),
                None,
                None,
                None,
                Some(2.0),
                Some(1.0),
                None,
                None,
                None,
                None,
                false,
            );
            clean(state);
        };
        let version = |state: &GfxState| match &state.nodes[&b].layer.texture {
            TextureRef::Snapshot(id) => *id,
            other => panic!("B shows {other:?}"),
        };
        let pixels = |state: &GfxState, id: CopyId| {
            state
                .frozen_surface(id)
                .unwrap()
                .pixel(0, 0)
                .unwrap()
                .to_vec()
        };
        size2(&mut state, &c);
        let first = version(&state);
        // The script re-issues the same SIZE2 every frame: the frozen version is reused.
        size2(&mut state, &c);
        assert_eq!(version(&state), first);
        let first_pixels = pixels(&state, first);
        // C's version is replaced (its buffer freed) right before C shows other pixels and
        // drives the same SIZE2: a reuse record keyed on the buffer address can meet the
        // fresh buffer on the freed address and keep the old scaled pixels for it.
        state.cgact_copy(CopyKind::Copy2, &d, &c, None, None, None, None);
        clean(&state);
        assert!(matches!(
            state.nodes[&c].layer.texture,
            TextureRef::Snapshot(_)
        ));
        size2(&mut state, &c);
        let second = version(&state);
        assert_ne!(second, first);
        assert_ne!(pixels(&state, second), first_pixels);
        size2(&mut state, &c);
        assert_eq!(version(&state), second);
    }

    #[test]
    fn diagnostic_cache_and_extra_image_diagnostics_remain_sorted() {
        let mut state = state();
        state.push_diag("ZTEST", error::verbose("zz.test", "last"));
        state.push_diag("ATEST", error::verbose("aa.test", "first"));
        let id = LayerId::new(b"TEXT".to_vec());
        state
            .text_draws
            .entry(id.clone())
            .or_default()
            .draws
            .push_back(TextDraw {
                target: id,
                bytes: vec![b'A'],
                codec: yu_format::Codec::Cp932,
                x: 0,
                y: 0,
                style: TextStyle::default(),
                set: 0,
                bno: None,
                image: Some(crate::text::TextImage {
                    asset: b"glyph.png".to_vec(),
                    cell: None,
                    width: 1,
                    height: 1,
                    tint: None,
                }),
            });

        for _ in 0..2 {
            let frame = state.frame();
            assert!(frame.diagnostics.windows(2).all(|pair| (
                &pair[0].code,
                &pair[0].command,
                &pair[0].detail
            ) <= (
                &pair[1].code,
                &pair[1].command,
                &pair[1].detail
            )));
            assert_eq!(
                frame
                    .diagnostics
                    .iter()
                    .filter(|diag| diag.code == "gfx.text.image_draws")
                    .count(),
                1
            );
        }
    }

    #[test]
    fn reusing_a_source_only_layer_prunes_mutable_image_reads() {
        let mut state = state();
        let path = LayerId::new(b"tmp".to_vec());
        let mut op = snapshot_image_op(571, &path, CopyId(551));
        op.target = Some(LayerId::new(b"dest".to_vec()));
        op.source_texture = None;
        state.push_image_log(op);
        state.frame_start_seq = 1000;
        state.create_image(&path, TextureRef::SolidBlack1x1, None);
        assert!(state.image_log.is_empty());
        assert!(state.image_source_counts.is_empty());
    }

    #[test]
    fn create_image_rebuilds_snapshot_readers_after_pruning_old_layers() {
        let mut state = state();
        let path = LayerId::new(b"tmp".to_vec());
        state.push_image_log(snapshot_image_op(571, &path, CopyId(551)));
        state.push_image_log(snapshot_image_op(574, &path, CopyId(553)));
        state.frame_start_seq = 1_000;

        state.create_image(&path, TextureRef::SolidBlack1x1, None);

        assert_eq!(state.snapshot_readers(), state.scan_snapshot_readers());
        assert!(!state.snapshot_reads.contains_key(&CopyId(551)));
        assert!(!state.snapshot_reads.contains_key(&CopyId(553)));
    }
}

#[cfg(test)]
mod subtitle_overlay_tests {
    use super::*;
    use crate::RectI;
    use yu_rt::tables::YscmTable;

    fn state() -> GfxState {
        let table = yu_format::yscm::CommandTable {
            version: 495,
            commands: Vec::new(),
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        };
        let params = ParamTable::new(YscmTable::from_format(table).unwrap());
        GfxState::new(params, GfxConfig::new(Viewport::new(1024, 768)))
    }

    fn subtitle() -> SubtitleOverlay {
        SubtitleOverlay {
            asset: b":subtitle/current".to_vec(),
            rect: RectI {
                x: 312,
                y: 700,
                width: 400,
                height: 40,
            },
        }
    }

    #[test]
    fn normal_frame_draws_subtitle_topmost() {
        let mut state = state();
        state.set_subtitle_overlay(Some(subtitle()));
        let frame = state.frame();
        let screen = frame
            .passes
            .iter()
            .find(|p| p.target == PassTarget::Screen)
            .expect("the screen pass");
        let Some(Op::Layer(last)) = screen.ops.last() else {
            panic!("subtitles should be the screen pass's last op");
        };
        assert_eq!(last.id.display(), ":/SUBTITLE");

        assert_eq!(
            frame.layers.last().unwrap().id.display(),
            ":/SUBTITLE",
            "the subtitle layer should be last in f.layers (max z)"
        );
    }

    #[test]
    fn movie_frame_draws_subtitle_above_movie() {
        let mut state = state();
        state.set_movie_overlay(Some(MovieOverlay {
            asset: b":movie/current".to_vec(),
            rect: RectI {
                x: 0,
                y: 0,
                width: 1024,
                height: 768,
            },
        }));
        state.set_subtitle_overlay(Some(subtitle()));
        let frame = state.frame();
        assert!(frame.layers.iter().any(|l| l.id.display() == ":/MOVIE"));
        let last = frame.layers.last().unwrap();
        assert_eq!(last.id.display(), ":/SUBTITLE");
        assert_eq!(
            frame.passes.len(),
            1,
            "movie mode is still a single screen pass"
        );
        assert_eq!(frame.passes[0].ops.len(), 2, "movie layer + subtitle layer");
    }

    #[test]
    fn clearing_subtitle_removes_layer() {
        let mut state = state();
        state.set_subtitle_overlay(Some(subtitle()));
        state.set_subtitle_overlay(None);
        let frame = state.frame();
        assert!(!frame.layers.iter().any(|l| l.id.display() == ":/SUBTITLE"));
    }

    #[test]
    fn snapshot_capture_excludes_subtitle() {
        let mut state = state();
        state.set_subtitle_overlay(Some(subtitle()));
        if let Some(snapshot) = state.capture_screen_snapshot() {
            assert!(
                snapshot
                    .layer_ids
                    .iter()
                    .all(|id| id.display() != ":/SUBTITLE"),
                "screen snapshots must not include the subtitle layer"
            );
        }
    }
}

#[cfg(test)]
mod rectpaint_flag_tests {
    use super::*;
    use crate::test_evidence::{children, get, int, ints, rows};

    /// `reverse/evidence/rectpaint_flag_vectors.json` (real `0x42ba64`): the transparency flag after
    /// every RECTPAINT variant, through the same decision the command handler uses.
    #[test]
    fn paint_flag_matches_0474_rectpaint_vectors() {
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/rectpaint_flag_vectors.flat.tsv"
        ));
        let action = |name: &str| match name {
            "RECTPAINT" => ImageAction::RectPaint,
            "RECTPAINT2" => ImageAction::RectPaint2,
            "RECTPAINT3" => ImageAction::RectPaint3,
            other => panic!("unknown action {other}"),
        };
        let mut checked = 0;
        for i in children(&evidence, "cases") {
            let case = format!("cases.{i}");
            let name = get(&evidence, &format!("{case}.action")).trim_matches('"');
            let set = int(get(&evidence, &format!("{case}.set")));
            let region = ints(get(&evidence, &format!("{case}.region")));
            let initial = int(get(&evidence, &format!("{case}.initial_flag"))) == 1;
            let flag = int(get(&evidence, &format!("{case}.flag"))) == 1;
            let whole = region.iter().all(|v| *v < 0);
            let got = paint_flag(&action(name), Some(&EngineValue::Int(set)), whole);
            match got {
                Some(value) => assert_eq!(value, flag, "{case}: {name} set={set}"),
                None => assert_eq!(initial, flag, "{case}: {name} must leave the flag alone"),
            }
            checked += 1;
        }
        assert_eq!(checked, 12);
    }

    /// `rectpaint_flag_vectors_game.json` against the SDK run: the transparency flag after every
    /// RECTPAINT variant (12 cases, both initial flag states) is identical on the game build
    /// (`0x42ba64 -> 0x42b528`; the flag lives at `img+0x86` there, `+0x7e` on 0.474).
    #[test]
    fn rectpaint_flag_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/rectpaint_flag_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/rectpaint_flag_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/rectpaint_flag_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "1");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        assert_eq!(
            get(&check, "code.rectpaint.generated"),
            get(&diff, "twins.rectpaint")
        );
    }

    /// `render_boundary_vectors_game.json` against the SDK run: every leaf identical (RESIZE
    /// crops, ROTATION, SIZE2, RECTPAINT clipping/flag, COPY2 cases on the game build's
    /// handlers) and the diff report says so for all 21 cases.
    #[test]
    fn boundary_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/render_boundary_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/render_boundary_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/render_boundary_vectors_game_diff.flat.tsv"
        ));
        let mut identical = 0;
        for (path, value) in &diff {
            if path.ends_with(".identical") {
                assert_eq!(value, "true", "{path}");
                identical += 1;
            }
        }
        assert_eq!(identical, 21);
        assert_eq!(get(&diff, "identical_cases"), "21");
    }

    /// `reverse/evidence/render_boundary_vectors.json` `rectpaint*` (real handler, 4x4 layer):
    /// the flag after each clipped, reversed and whole-cover region, through the same
    /// `whole_layer` decision the command handler and the image log use. A reversed region
    /// writes nothing (`changed = []`) and still sets the flag.
    #[test]
    fn paint_flag_boundary_regions_match_0474_vectors() {
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/render_boundary_vectors.flat.tsv"
        ));
        let size = Some(SizeU32 {
            width: 4,
            height: 4,
        });
        for key in [
            "rectpaint52_2_2_9_9_set020304",
            "rectpaint52_-1_-1_2_2_set020304",
            "rectpaint53_2_2_9_9_set000080",
            "rectpaint53_2_2_1_1_set000080",
            "rectpaint54_-1_-1_2_2_set020304",
            "rectpaint53_0_0_3_3_set0000ff",
        ] {
            let fields: Vec<&str> = key.split('_').collect();
            let action = match fields[0] {
                "rectpaint52" => ImageAction::RectPaint,
                "rectpaint53" => ImageAction::RectPaint2,
                "rectpaint54" => ImageAction::RectPaint3,
                other => panic!("{other}"),
            };
            let region: Vec<i64> = fields[1..5].iter().map(|v| v.parse().unwrap()).collect();
            let set = i64::from_str_radix(fields[5].trim_start_matches("set"), 16).unwrap();
            let changed = ints(get(&evidence, &format!("{key}.changed")));
            if region[2] < region[0] || region[3] < region[1] {
                assert!(
                    changed.is_empty(),
                    "{key}: a reversed region writes nothing"
                );
            }
            let whole = region_covers_whole(
                size,
                Some(region[0] as f64),
                Some(region[1] as f64),
                Some(region[2] as f64),
                Some(region[3] as f64),
            );
            let flag = paint_flag(&action, Some(&EngineValue::Int(set)), whole);
            let recorded = int(get(&evidence, &format!("{key}.flag")));
            match flag {
                Some(value) => assert_eq!(value, recorded == 1, "{key}"),
                // The harness layer starts with flag 0; "leave it alone" keeps it 0.
                None => assert_eq!(recorded, 0, "{key}: RECTPAINT leaves the flag alone"),
            }
        }
        assert!(region_covers_whole(size, None, None, None, None));
        assert!(!region_covers_whole(
            size,
            Some(0.0),
            Some(0.0),
            Some(2.0),
            Some(3.0)
        ));
        assert!(!region_covers_whole(
            size,
            Some(0.0),
            Some(0.0),
            Some(3.0),
            Some(2.0)
        ));
        assert!(region_covers_whole(
            size,
            Some(-9.0),
            Some(-9.0),
            Some(99.0),
            Some(99.0)
        ));
        assert!(region_covers_whole(None, None, None, None, None));
        assert!(!region_covers_whole(None, Some(0.0), None, None, None));
    }
}

#[cfg(test)]
mod alpha_zero_leaf_tests {
    use super::*;
    use yu_rt::tables::YscmTable;

    fn state() -> GfxState {
        let table = yu_format::yscm::CommandTable {
            version: 495,
            commands: Vec::new(),
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        };
        let params = ParamTable::new(YscmTable::from_format(table).unwrap());
        GfxState::new(params, GfxConfig::new(Viewport::new(1024, 768)))
    }

    fn add(state: &mut GfxState, name: &str, alpha: i16, z: i64) -> LayerId {
        let id = LayerId::new(format!(":/W0/{name}").into_bytes());
        state.create_image(
            &id,
            TextureRef::SolidBlack1x1,
            Some(SizeU32 {
                width: 8,
                height: 8,
            }),
        );
        let layer = Arc::make_mut(&mut state.nodes.get_mut(&id).expect("layer").layer);
        layer.alpha = alpha;
        layer.z = z;
        state.invalidate_order(&id);
        id
    }

    #[test]
    fn missing_cg_property_writes_do_not_create_layers() {
        let mut state = state();
        let before = state.nodes.len();
        for (index, name) in ["E", "A", "X", "Y", "Z", "MODE"].into_iter().enumerate() {
            let raw = format!("MISSING{index}");
            state.apply_cg_resolved(
                raw.as_bytes(),
                None,
                &[(std::rc::Rc::from(name), EngineValue::Int(0), false)],
            );
            let path = path::normalize(raw.as_bytes(), None, false).path;
            assert!(!state.nodes.contains_key(&path), "{name} created {raw}");
        }
        assert_eq!(state.nodes.len(), before);
    }

    #[test]
    fn empty_file_still_creates_a_layer() {
        let mut state = state();
        state.apply_cg_resolved(
            b"EMPTY",
            None,
            &[
                (
                    std::rc::Rc::from("FILE"),
                    EngineValue::Str(Vec::new()),
                    false,
                ),
                (std::rc::Rc::from("E"), EngineValue::Int(1), false),
                (std::rc::Rc::from("Z"), EngineValue::Int(1), false),
            ],
        );
        let path = path::normalize(b"EMPTY", None, false).path;
        let layer = state.layer(&path).expect("FILE='' creates the layer");
        assert!(matches!(layer.texture, TextureRef::SolidBlack1x1));
        assert_eq!(
            layer.image_size(),
            Some(SizeU32 {
                width: 1,
                height: 1
            })
        );
        assert_eq!(layer.fill, Some([128, 128, 128, 0]));
    }

    fn screen_layer_ids(frame: &CompositorFrame) -> Vec<String> {
        let screen = frame
            .passes
            .iter()
            .find(|p| p.target == PassTarget::Screen)
            .expect("the screen pass");
        screen
            .ops
            .iter()
            .filter_map(|op| match op {
                Op::Layer(layer) => Some(layer.id.display()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn root_order_tracks_removal_recreation_and_hidden_leaves() {
        let mut state = state();
        let root = LayerId::new(b":/OVERLAY");
        let roots = |s: &GfxState| {
            s.sorted_children(None, &mut ProbeCache::default())
                .iter()
                .map(|id| (*id).clone())
                .collect::<Vec<_>>()
        };
        let initial = roots(&state);
        state.create_group(&root);
        assert!(roots(&state).contains(&root));
        state.remove_subtree(&root);
        assert_eq!(roots(&state), initial);
        state.create_image(&root, TextureRef::SolidBlack1x1, None);
        Arc::make_mut(&mut state.nodes.get_mut(&root).unwrap().layer).alpha = 0;
        assert_eq!(roots(&state), initial);
        Arc::make_mut(&mut state.nodes.get_mut(&root).unwrap().layer).alpha = 256;
        assert!(roots(&state).contains(&root));
    }

    #[test]
    fn snapshot_replay_keeps_referenced_layers_in_draw_order() {
        let mut state = state();
        let top = add(&mut state, "A", 256, 2);
        let hidden = add(&mut state, "HIDDEN", 0, 1);
        let bottom = add(&mut state, "Z", 256, 0);
        let snapshot = state.capture_screen_snapshot().unwrap();
        assert!(snapshot.layers.iter().any(|l| l.id == hidden));
        let replay = snapshot.replay_layers();
        assert_eq!(
            replay.iter().map(|l| &l.id).collect::<Vec<_>>(),
            [&bottom, &top]
        );
        assert!(replay
            .iter()
            .all(|l| Arc::ptr_eq(l, &state.nodes[&l.id].layer)));
    }

    #[test]
    fn alpha_zero_leaf_is_not_drawn_until_revealed() {
        let mut state = state();
        let shown = add(&mut state, "SHOWN", 256, 0);
        let hidden = add(&mut state, "HIDDEN", 0, 1);

        let frame = state.frame();
        let ops = screen_layer_ids(&frame);
        assert!(
            ops.contains(&shown.display()),
            "visible layers should be on screen: {ops:?}"
        );
        assert!(
            !ops.contains(&hidden.display()),
            "an A=0 empty leaf must not emit draw ops: {ops:?}"
        );
        assert!(
            !frame.layers.iter().any(|l| l.id == hidden),
            "an A=0 unreferenced empty leaf does not enter the frame state table"
        );
        assert!(frame.layers.iter().any(|l| l.id == shown));

        Arc::make_mut(&mut state.nodes.get_mut(&hidden).expect("layer").layer).alpha = 256;
        state.invalidate_order(&hidden);
        let frame = state.frame();
        let ops = screen_layer_ids(&frame);
        assert_eq!(
            ops,
            vec![shown.display(), hidden.display()],
            "after display it sorts after visible layers by (z, seq)"
        );
    }

    /// `unsized_set_vectors.json` (the real compositor on both builds, identical 9/9): a layer set
    /// created without SX/SY owns no canvas — the compositor skips it like a 0x0 image layer, E and
    /// A notwithstanding, so none of its children reaches the screen; a sized set composes its
    /// children into its canvas (clipped to it) and covers its parent with that canvas;
    /// `CGINFO[SX/SY]` of an unsized set reports 0; COPY2 from it leaves the target alone; a child
    /// command whose parent set does not exist is rejected. The port gives an unsized set a 0x0
    /// canvas (a window's root set stays the window; a parent set the port creates implicitly for
    /// such a child gets the viewport, the engine having rejected the command).
    #[test]
    fn unsized_set_is_never_composed() {
        use crate::test_evidence::{get, int, ints, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/unsized_set_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/unsized_set_vectors_game.flat.tsv"
        ));
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/unsized_set_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "identical_cases"), "10");
        assert_eq!(get(&diff, "differing_leaves"), "0");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        assert_eq!(
            get(&diff, "twins.cginfo"),
            get(&check, "derived.cginfo_handler.game")
        );
        assert_eq!(
            get(&diff, "twins.lookup"),
            get(&check, "code.lookup.generated")
        );
        assert_eq!(get(&diff, "twins.cg"), get(&check, "handlers.1.game"));
        for case in ["unsized", "explicit_0x0", "unsized_e0", "unsized_a128"] {
            let base = format!("{case}.");
            assert_eq!(int(get(&sdk, &format!("{base}pixels.red"))), 0, "{case}");
            assert_eq!(int(get(&sdk, &format!("{base}pixels.green"))), 16, "{case}");
            assert_eq!(
                get(&sdk, &format!("{base}jobs.0.child")),
                "\"BG\"",
                "{case}"
            );
            assert!(
                !sdk.iter().any(|(k, _)| k == &format!("{base}jobs.1.job")),
                "{case}: no job for the set or its child"
            );
        }
        assert_eq!(get(&sdk, "sized_4x4.jobs.0.child"), "\"A\"");
        assert_eq!(get(&sdk, "sized_4x4.jobs.1.child"), "\"G\"");
        assert_eq!(int(get(&sdk, "sized_4x4.pixels.red")), 4);
        assert_eq!(ints(get(&sdk, "sized_2x2_child_1_1.jobs.1.dst_xy")), [1, 1]);
        assert_eq!(int(get(&sdk, "sized_2x2_child_1_1.pixels.red")), 1);
        assert_eq!(get(&sdk, "sized_2x2_child_outside.jobs.0.child"), "\"BG\"");
        assert_eq!(get(&sdk, "sized_2x2_child_outside.jobs.1.child"), "\"G\"");
        assert_eq!(ints(get(&sdk, "cginfo.unsized_sx.let")), [0]);
        assert_eq!(ints(get(&sdk, "cginfo.unsized_sy.let")), [0]);
        assert_eq!(ints(get(&sdk, "cginfo.sized_sx.let")), [2]);
        assert_eq!(ints(get(&sdk, "cginfo.sized_sy.let")), [3]);
        assert_eq!(int(get(&sdk, "copy2_from_unsized.d_w")), 2);
        assert_eq!(int(get(&sdk, "copy2_from_unsized.d_h")), 2);
        // a child command whose parent set does not exist creates nothing
        assert_eq!(int(get(&sdk, "child_of_missing_set.ret")), 4294967295);
        assert_eq!(
            ints(get(&sdk, "child_of_missing_set.errors")),
            [100230, 100240]
        );
        assert_eq!(int(get(&sdk, "child_of_missing_set.root_children")), 0);

        let scene = |sized: bool| {
            let mut state = state();
            let g = LayerId::new(b":/W0/G".to_vec());
            state.create_group(&g);
            if sized {
                state.apply_cg_resolved(
                    b"G/",
                    None,
                    &[
                        (std::rc::Rc::from("SX"), EngineValue::Int(2), false),
                        (std::rc::Rc::from("SY"), EngineValue::Int(2), false),
                    ],
                );
            }
            let a = add(&mut state, "G/A", 256, 1);
            add(&mut state, "BG", 256, 0);
            (state, g, a)
        };
        let (state, g, a) = scene(false);
        assert_eq!(
            state
                .query_layer_size(&state.nodes[&g].layer, true)
                .unwrap(),
            0,
            "CGINFO[SX] of an unsized set is 0"
        );
        let frame = state.frame();
        let screen = frame
            .passes
            .iter()
            .find(|p| p.target == PassTarget::Screen)
            .expect("the screen pass");
        assert!(
            !screen
                .ops
                .iter()
                .any(|op| matches!(op, Op::Group(draw) if draw.offscreen == g)),
            "an unsized set is not drawn"
        );
        assert!(
            !screen_layer_ids(&frame).contains(&a.display()),
            "its children do not reach the screen"
        );
        assert!(
            !frame
                .passes
                .iter()
                .any(|p| p.target == PassTarget::Offscreen(g.clone())),
            "an unsized set gets no offscreen pass"
        );
        let (state, g, a) = scene(true);
        assert_eq!(
            state
                .query_layer_size(&state.nodes[&g].layer, false)
                .unwrap(),
            2
        );
        let frame = state.frame();
        let offscreen = frame
            .passes
            .iter()
            .find(|p| p.target == PassTarget::Offscreen(g.clone()))
            .expect("a sized set composes its children into its canvas");
        assert!(offscreen
            .ops
            .iter()
            .any(|op| matches!(op, Op::Layer(l) if l.id == a)));
        let screen = frame
            .passes
            .iter()
            .find(|p| p.target == PassTarget::Screen)
            .expect("the screen pass");
        assert!(screen
            .ops
            .iter()
            .any(|op| matches!(op, Op::Group(draw) if draw.offscreen == g)));
    }
    #[test]
    fn zz_probe_es53back_z() {
        use yu_rt::event::{ArgValue, Domain, VmEvent};
        let cg_args: Vec<&str> = "ID E A X Y Z SX SY TSX TSY MIPMAP TEX DXBUF DXDRAW FX FY FBX FBY FRX FRY FRZ FCX FCY FSD FMD FQU FID F REMALLOC FILE RID MID MFILE T TID TA MODE CASH LINT LINT2".split(' ').collect();
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![yu_format::yscm::Command {
                    name: "CG".into(),
                    argc: cg_args.len() as u8,
                    args: cg_args
                        .iter()
                        .map(|n| yu_format::yscm::Arg {
                            name: (*n).into(),
                            flag: u8::from(*n == "ID" || *n == "FILE"),
                            kind: 0,
                        })
                        .collect(),
                }],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let mut state = GfxState::new(table, GfxConfig::new(Viewport::new(1024, 768)));
        // the layer already exists (created earlier in the boot script) when the traced command runs
        state.consume_events(&[VmEvent::DomainCall {
            frame: 0,
            domain: Domain::Graphics,
            name: "CG".into(),
            args: vec![
                ArgValue::new(0, Value::Str(b"ES.53BACK".to_vec())),
                ArgValue::new(5, Value::Int(1)),
                ArgValue::new(1, Value::Int(1)),
                ArgValue::new(29, Value::Str(Vec::new())),
            ],
            script: Some(9),
            pc: Some(90),
        }]);
        let before = state
            .layer(&LayerId::new(b":/W0/ES.53BACK".to_vec()))
            .unwrap()
            .z;
        eprintln!("ZZ before={before}");
        let args = vec![
            ArgValue::new(0, Value::Str(b"ES.53BACK".to_vec())),
            ArgValue::new(5, Value::Float(9.9e9)),
            ArgValue::new(3, Value::Int(9999)),
            ArgValue::new(4, Value::Int(0)),
            ArgValue::new(6, Value::Int(256)),
            ArgValue::new(7, Value::Int(768)),
            ArgValue::new(29, Value::Str(Vec::new())),
        ];
        state.consume_events(&[VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CG".into(),
            args,
            script: Some(9),
            pc: Some(100),
        }]);
        let layer = state
            .layer(&LayerId::new(b":/W0/ES.53BACK".to_vec()))
            .expect("layer");
        eprintln!(
            "ZZ z={} x={} y={} w={:?} alpha_aware={}",
            layer.z,
            layer.transform.x,
            layer.transform.y,
            layer.image_size(),
            layer.alpha_aware
        );
        assert_eq!(layer.z, 9900000000);
    }

    #[test]
    fn hidden_setting_layers_reuse_order_and_remain_addressable() {
        let mut state = state();
        let shown = add(&mut state, "SHOWN", 256, 1);
        let hidden = add(&mut state, "HIDDEN", 0, 0);
        let parent = state.nodes[&hidden].parent.clone().unwrap();
        let _ = state.frame();
        let order = state.child_order(&state.nodes[&parent]);
        let mut probe = ProbeCache::default();
        let children = state.sorted_children(Some(&parent), &mut probe);
        assert_eq!(children.as_ref(), &[&shown]);
        assert!(std::rc::Rc::ptr_eq(
            &order,
            &state.child_order(&state.nodes[&parent])
        ));
        state.set_layer_asset(
            &hidden,
            b"test".to_vec(),
            SizeU32 {
                width: 8,
                height: 8,
            },
        );
        assert!(state.child_order(&state.nodes[&parent]).contains(&hidden));
        assert!(state.frame().layers.iter().any(|l| l.id == hidden));
    }

    #[test]
    fn z_change_reorders_cached_children() {
        let mut state = state();
        let a = add(&mut state, "A", 256, 0);
        let b = add(&mut state, "B", 256, 1);
        let c = add(&mut state, "C", 256, 2);
        assert_eq!(
            screen_layer_ids(&state.frame()),
            vec![a.display(), b.display(), c.display()]
        );

        Arc::make_mut(&mut state.nodes.get_mut(&b).expect("layer").layer).z = 10;
        state.invalidate_order(&b);
        assert_eq!(
            screen_layer_ids(&state.frame()),
            vec![a.display(), c.display(), b.display()],
            "after a Z change it reorders by the new order"
        );
    }

    #[test]
    /// `render_compositor_vectors.json` `r1_z_order_and_reinsert` (real `0x457c44` / `0x429ecc`) and
    /// its game-build twin (`render_compositor_vectors_game.json`, `0x459df4` / `0x429954`):
    /// siblings ascend in Z with FIFO ties, a `CG[Z=]` update moves the layer to the tail of the
    /// target bucket, extreme Z values keep their order.
    fn cg_z_update_reinserts_at_tail_of_target_z_bucket() {
        use crate::test_evidence::{get, rows};
        for evidence in [
            rows(include_str!(
                "../../../../reverse/evidence/render_compositor_vectors.flat.tsv"
            )),
            rows(include_str!(
                "../../../../reverse/evidence/render_compositor_vectors_game.flat.tsv"
            )),
        ] {
            let base = "r1_z_order_and_reinsert";
            // `[["zneg",-5],["z0",0]]` -> [("zneg", -5), ("z0", 0)]
            let order = |path: &str| -> Vec<(String, i64)> {
                let text = get(&evidence, &format!("{base}.{path}"));
                let mut pairs = Vec::new();
                let mut name = String::new();
                let mut number = String::new();
                let mut in_name = false;
                for ch in text.chars() {
                    match ch {
                        '"' => {
                            if in_name {
                                in_name = false;
                            } else {
                                in_name = true;
                                name.clear();
                            }
                        }
                        _ if in_name => name.push(ch),
                        '-' | '0'..='9' => number.push(ch),
                        ',' | ']' if !number.is_empty() => {
                            pairs.push((name.clone(), number.parse().expect("z")));
                            number.clear();
                        }
                        _ => {}
                    }
                }
                pairs
            };
            let names = |pairs: &[(String, i64)]| -> Vec<String> {
                pairs
                    .iter()
                    .map(|(name, _)| format!(":/W0/{name}"))
                    .collect()
            };
            let mut state = state();
            for (name, z) in order("ascending_order") {
                add(&mut state, &name, 256, z);
            }
            let drawn: Vec<String> = get(&evidence, &format!("{base}.ascending_drawn"))
                .split('"')
                .filter(|cell| {
                    !cell.trim().is_empty()
                        && !cell.contains(',')
                        && !cell.contains('[')
                        && !cell.contains(']')
                })
                .map(|name| format!(":/W0/{name}"))
                .collect();
            assert_eq!(
                screen_layer_ids(&state.frame()),
                drawn,
                "siblings ascend in Z"
            );
            // The reinsert scenario is a fresh sibling set A/B/C (Z 10/20/20).
            let mut state = super::alpha_zero_leaf_tests::state();
            for (name, z) in order("before_reinsert") {
                add(&mut state, &name, 256, z);
            }
            assert_eq!(
                screen_layer_ids(&state.frame()),
                names(&order("before_reinsert"))
            );
            state.apply_cg_resolved(
                b"A",
                None,
                &[(std::rc::Rc::from("Z"), EngineValue::Int(20), false)],
            );
            assert_eq!(
                screen_layer_ids(&state.frame()),
                names(&order("after_z_change_to_20")),
                "moving A into Z=20 places it at the tail, matching 0x429ecc -> 0x457c44"
            );
            state.apply_cg_resolved(
                b"B",
                None,
                &[(std::rc::Rc::from("Z"), EngineValue::Int(20), false)],
            );
            assert_eq!(
                screen_layer_ids(&state.frame()),
                names(&order("after_same_z_reassign")),
                "re-assigning B to its existing Z=20 moves it to the tail"
            );
            let before = state.frame();
            state.apply_cg_resolved(
                b"B",
                None,
                &[(std::rc::Rc::from("Z"), EngineValue::Int(20), false)],
            );
            let after = state.frame();
            assert!(
                before.same_output(&after),
                "re-assigning the tail layer to its own Z leaves frame output unchanged"
            );
            let mut extreme = super::alpha_zero_leaf_tests::state();
            for (name, z) in [("lo", i64::MIN), ("mid", 0), ("hi", i64::MAX)] {
                add(&mut extreme, name, 256, z);
            }
            let drawn: Vec<String> = get(&evidence, &format!("{base}.extreme_i64_drawn"))
                .trim_matches(|c| c == '[' || c == ']')
                .split(',')
                .map(|name| format!(":/W0/{}", name.trim().trim_matches('"')))
                .collect();
            assert_eq!(screen_layer_ids(&extreme.frame()), drawn);
        }
    }

    /// `p0_cginfo_vectors_game.json` against the SDK run: every leaf identical, the diff report
    /// says so for all three sections, and the SET/SET2 keyword numbers it recorded are the
    /// handler-pair derivation of the address check.
    #[test]
    fn cginfo_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/p0_cginfo_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/p0_cginfo_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/p0_cginfo_vectors_game_diff.flat.tsv"
        ));
        for case in ["basic_queries", "onmouse", "trim"] {
            assert_eq!(get(&diff, &format!("{case}.identical")), "true", "{case}");
        }
        assert_eq!(get(&diff, "identical_cases"), "3");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        for (twins, derived) in [
            ("twins.cginfo", "derived.cginfo_handler.game"),
            ("twins.info_read", "derived.cginfo_value_read.game"),
        ] {
            assert_eq!(get(&diff, twins), get(&check, derived), "{twins}");
        }
        assert_eq!(get(&diff, "twins.set_set2_keywords"), "[22,23]");
        assert_eq!(get(&check, "keywords.set.game"), "22");
        assert_eq!(get(&check, "keywords.set2.game"), "23");
    }

    #[test]
    fn cginfo_onmouse_accumulates_group_offset_checks_window_bounds_and_packs_rrggbb() {
        struct FixedSampler;
        impl TextureSampler for FixedSampler {
            fn size(&mut self, _: &TextureRef) -> Option<SizeU32> {
                Some(SizeU32 {
                    width: 4,
                    height: 4,
                })
            }
            fn sample(&mut self, _: &TextureRef, x: i64, y: i64) -> Option<[u8; 4]> {
                Some(match (x, y) {
                    (0, 0) => [0x33, 0x22, 0x11, 0x00],
                    (1, 1) => [0x66, 0x55, 0x44, 0x80],
                    (2, 2) => [0x99, 0x88, 0x77, 0xff],
                    _ => [0, 0, 0, 0],
                })
            }
        }
        let params = [
            "ID", "ONMOUSE", "ONMOUSE2", "ONMOUSE3", "COLOR", "SET", "SET2",
        ];
        let cmd = yu_format::yscm::Command {
            name: "CGINFO".into(),
            argc: params.len() as u8,
            args: params
                .into_iter()
                .map(|n| yu_format::yscm::Arg {
                    name: n.into(),
                    flag: u8::from(n == "ID"),
                    kind: 0,
                })
                .collect(),
        };
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![cmd],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(100, 100)));
        state.apply_cg_resolved(
            b"G/",
            None,
            &[
                (std::rc::Rc::from("X"), EngineValue::Int(10), false),
                (std::rc::Rc::from("Y"), EngineValue::Int(20), false),
                (std::rc::Rc::from("SX"), EngineValue::Int(40), false),
                (std::rc::Rc::from("SY"), EngineValue::Int(40), false),
                (std::rc::Rc::from("Z"), EngineValue::Int(5), false),
            ],
        );
        state.apply_cg_resolved(
            b"G/L",
            None,
            &[
                (
                    std::rc::Rc::from("FILE"),
                    EngineValue::Str(b"img".to_vec()),
                    false,
                ),
                (std::rc::Rc::from("X"), EngineValue::Int(5), false),
                (std::rc::Rc::from("Y"), EngineValue::Int(6), false),
                (std::rc::Rc::from("Z"), EngineValue::Int(10), false),
            ],
        );
        let q = |state: &GfxState, flag: &str, x: i64, y: i64| {
            let slot = |n: &str| {
                table
                    .params("CGINFO")
                    .unwrap()
                    .iter()
                    .position(|p| p.name == n)
                    .unwrap() as u8
            };
            let args = vec![
                yu_rt::event::ArgValue {
                    slot: slot("ID"),
                    value: Value::Str(b"G/L".to_vec()),
                    offset: false,
                    compound: 0,
                    reference: None,
                },
                yu_rt::event::ArgValue {
                    slot: slot(flag),
                    value: Value::Int(i64::from(flag == "COLOR")),
                    offset: false,
                    compound: 0,
                    reference: None,
                },
                yu_rt::event::ArgValue {
                    slot: slot("SET"),
                    value: Value::Int(x),
                    offset: false,
                    compound: 0,
                    reference: None,
                },
                yu_rt::event::ArgValue {
                    slot: slot("SET2"),
                    value: Value::Int(y),
                    offset: false,
                    compound: 0,
                    reference: None,
                },
            ];
            state
                .query_info_with("CGINFO", &args, Some(&mut FixedSampler))
                .unwrap()
        };
        // `p0_cginfo_vectors.json` `onmouse` (real CGINFO handler; the game-build twin
        // `p0_cginfo_vectors_game.json` is leaf-for-leaf identical — the 2014 handler reads
        // SET/SET2 at keywords 22/23 instead of 21/22, recorded in
        // `p0_cginfo_vectors_game_diff.json`): every query below with the
        // value the engine returned. World (15,26) is local (0,0) = RGBA(0x33,0x22,0x11,0x00)
        // -> 0x332211 (B|G<<8|R<<16); ONMOUSE2 reads alpha, ONMOUSE3 both.
        use crate::test_evidence::{get, int, rows};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/p0_cginfo_vectors.flat.tsv"
        ));
        let expect = |name: &str| int(get(&evidence, &format!("onmouse.{name}.val")));
        assert_eq!(
            q(&state, "ONMOUSE", 15, 26),
            Value::Int(expect("onmouse_cursor_15_26_transp"))
        );
        assert_eq!(
            q(&state, "ONMOUSE2", 15, 26),
            Value::Int(expect("onmouse2_cursor_15_26_transp"))
        );
        assert_eq!(
            q(&state, "ONMOUSE3", 15, 26),
            Value::Int(expect("onmouse3_cursor_15_26_transp"))
        );
        assert_eq!(
            q(&state, "ONMOUSE", 16, 27),
            Value::Int(expect("onmouse_override_16_27_semi"))
        );
        assert_eq!(
            q(&state, "ONMOUSE2", 16, 27),
            Value::Int(expect("onmouse2_override_16_27_semi"))
        );
        assert_eq!(
            q(&state, "ONMOUSE3", 16, 27),
            Value::Int(expect("onmouse3_override_16_27_semi"))
        );
        assert_eq!(
            q(&state, "ONMOUSE", 17, 28),
            Value::Int(expect("onmouse_override_17_28_opaque"))
        );
        assert_eq!(
            q(&state, "ONMOUSE2", 17, 28),
            Value::Int(expect("onmouse2_override_17_28_opaque"))
        );
        assert_eq!(
            q(&state, "ONMOUSE3", 17, 28),
            Value::Int(expect("onmouse3_override_17_28_opaque"))
        );
        assert_eq!(
            q(&state, "ONMOUSE", 14, 26),
            Value::Int(expect("onmouse_outside_layer_14_26"))
        );
        assert_eq!(
            q(&state, "ONMOUSE2", 19, 26),
            Value::Int(expect("onmouse2_outside_layer_19_26"))
        );
        assert_eq!(
            q(&state, "ONMOUSE", 100, 26),
            Value::Int(expect("onmouse_outside_window_100_26"))
        );
        assert_eq!(
            q(&state, "ONMOUSE", -1, 26),
            Value::Int(expect("onmouse_neg_window_-1_26"))
        );
        assert_eq!(q(&state, "COLOR", 1, 1), Value::Int(0x665544));
        // Hidden (E=0) and A=0 layers still answer ONMOUSE2 with the pixel alpha.
        fn layer_of(state: &mut GfxState) -> &mut Layer {
            Arc::make_mut(
                &mut state
                    .nodes
                    .get_mut(&path::normalize(b"G/L", None, false).path)
                    .expect("layer")
                    .layer,
            )
        }
        layer_of(&mut state).visible = false;
        assert_eq!(
            q(&state, "ONMOUSE2", 17, 28),
            Value::Int(int(get(&evidence, "onmouse.onmouse2_when_E0")))
        );
        layer_of(&mut state).visible = true;
        layer_of(&mut state).alpha = 0;
        assert_eq!(
            q(&state, "ONMOUSE2", 17, 28),
            Value::Int(int(get(&evidence, "onmouse.onmouse2_when_A0")))
        );
    }

    /// `p0_cginfo_vectors.json` `basic_queries`: the CGINFO property reads of a layer created
    #[test]
    fn lint_and_lint2_queries_match_numbered_and_scalar_writes() {
        fn configured() -> (GfxState, ParamTable) {
            let params = ["ID", "LINT", "LINT2"];
            let cmd = yu_format::yscm::Command {
                name: "CGINFO".into(),
                argc: params.len() as u8,
                args: params
                    .into_iter()
                    .map(|n| yu_format::yscm::Arg {
                        name: n.into(),
                        flag: u8::from(n == "ID"),
                        kind: 0,
                    })
                    .collect(),
            };
            let table = ParamTable::new(
                YscmTable::from_format(yu_format::yscm::CommandTable {
                    version: 474,
                    commands: vec![cmd],
                    messages: Vec::new(),
                    key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
                })
                .unwrap(),
            );
            let mut state = GfxState::new(
                table.clone(),
                GfxConfig::new(Viewport::new(100, 100)).with_button_number_info(true),
            );
            state.cg_names = vec![
                Some(std::rc::Rc::from("LINT")),
                Some(std::rc::Rc::from("LINT2")),
            ];
            state.apply_cg_resolved(
                b"BTN_A1",
                None,
                &[
                    (
                        std::rc::Rc::from("FILE"),
                        EngineValue::Str(b"img".to_vec()),
                        false,
                    ),
                    (std::rc::Rc::from("Z"), EngineValue::Int(1), false),
                ],
            );
            (state, table)
        }

        fn query(state: &GfxState, table: &ParamTable, id: &[u8], field: &str) -> Value {
            let slot = |name: &str| {
                table
                    .params("CGINFO")
                    .unwrap()
                    .iter()
                    .position(|p| p.name == name)
                    .unwrap() as u8
            };
            state
                .query_info(
                    "CGINFO",
                    &[
                        ArgValue::new(slot("ID"), Value::Str(id.to_vec())),
                        ArgValue::new(slot(field), Value::Int(1)),
                    ],
                )
                .unwrap()
        }

        let (mut scalar, table) = configured();
        scalar.apply_cg_parts(
            b"BTN_A1",
            None,
            &[
                ArgValue::new(0, Value::Int(11)),
                ArgValue::new(1, Value::Int(22)),
            ],
            5,
            Some(1),
            Some(2),
        );
        assert_eq!(query(&scalar, &table, b"BTN_A1", "LINT"), Value::Int(11));
        assert_eq!(query(&scalar, &table, b"BTN_A1", "LINT2"), Value::Int(22));
        assert_eq!(query(&scalar, &table, b"MISSING", "LINT"), Value::Int(0));
        assert_eq!(query(&scalar, &table, b"MISSING", "LINT2"), Value::Int(0));

        let (mut batch, table) = configured();
        let names = [b"A".to_vec()];
        for slot in [0, 1] {
            batch.apply_numbered_cg(yu_rt::event::NumberedCg {
                prefix: b"BTN_",
                names: &names,
                suffix: b"1",
                slot,
                frame: 5,
                script: 1,
                pc: 2,
            });
        }
        assert_eq!(query(&batch, &table, b"BTN_A1", "LINT"), Value::Int(1));
        assert_eq!(query(&batch, &table, b"BTN_A1", "LINT2"), Value::Int(1));
        assert_eq!(query(&batch, &table, b"MISSING", "LINT"), Value::Int(0));
        assert_eq!(query(&batch, &table, b"MISSING", "LINT2"), Value::Int(0));
    }

    #[test]
    fn numbered_cg_matches_individual_writes_including_aliases_and_missing_layers() {
        let mut batch = state();
        let mut scalar = state();
        for s in [&mut batch, &mut scalar] {
            s.cg_names = vec![Some(std::rc::Rc::from("LINT2"))];
            add(s, "BTN_A1", 256, 0);
            add(s, "BTN_B1", 256, 1);
        }
        let a = LayerId::new(b":/W0/BTN_A1");
        let held = Arc::clone(&batch.nodes[&a].layer);
        let names = [
            b"A".to_vec(),
            b"B".to_vec(),
            b"new".to_vec(),
            b"A".to_vec(),
            b"x/../BTN_B".to_vec(),
        ];
        let mut host = crate::host::GfxHost::new(std::rc::Rc::new(std::cell::RefCell::new(batch)));
        for (i, name) in names.iter().enumerate() {
            let id = [b"BTN_".as_slice(), name, b"1"].concat();
            scalar.apply_cg_parts(
                &id,
                None,
                &[ArgValue::new(0, Value::Int(i as i64 + 1))],
                5,
                Some(1),
                Some(2),
            );
        }
        yu_rt::event::GraphicsHost::apply_numbered_cg(
            &mut host,
            yu_rt::event::NumberedCg {
                prefix: b"BTN_",
                names: &names,
                suffix: b"1",
                slot: 0,
                frame: 5,
                script: 1,
                pc: 2,
            },
        );
        let shared = host.state();
        let actual = shared.borrow();
        assert_eq!(actual.nodes.len(), scalar.nodes.len());
        for (id, expected) in &scalar.nodes {
            assert_eq!(actual.nodes[id].layer, expected.layer);
        }
        assert_eq!(
            actual.nodes[&a].layer.extra.get("LINT2"),
            Some(&EngineValue::Int(4))
        );
        assert!(!held.extra.contains_key("LINT2"));
    }

    #[test]
    fn button_number_rewrites_preserve_held_layers_and_skip_identical_values() {
        let mut state = state();
        state.cg_names = vec![
            Some(std::rc::Rc::from("LINT2")),
            Some(std::rc::Rc::from("LINT")),
        ];
        let id = add(&mut state, "BUTTON", 256, 0);
        for (slot, name) in [(0, "LINT2"), (1, "LINT")] {
            let set = |value| ArgValue::new(slot, Value::Int(value));
            state.apply_cg_parts(b"BUTTON", None, &[set(17)], 1, None, None);
            let snapshot = Arc::clone(&state.nodes[&id].layer);
            state.apply_cg_parts(b"BUTTON", None, &[set(17)], 2, None, None);
            assert!(Arc::ptr_eq(&snapshot, &state.nodes[&id].layer));
            state.apply_cg_parts(b"BUTTON", None, &[set(18)], 3, None, None);
            assert_eq!(snapshot.extra.get(name), Some(&EngineValue::Int(17)));
            assert_eq!(
                state.nodes[&id].layer.extra.get(name),
                Some(&EngineValue::Int(18))
            );
        }
    }

    #[test]
    fn cg_fast_path_skips_layer_clone_on_noop_and_applies_mutations() {
        let mut state = state();
        state.cg_names = vec![
            Some(std::rc::Rc::from("ID")),
            Some(std::rc::Rc::from("A")),
            Some(std::rc::Rc::from("Z")),
            Some(std::rc::Rc::from("X")),
        ];
        let a = add(&mut state, "A", 0, 0);
        let b = add(&mut state, "B", 256, 1);
        state.apply_cg_parts(
            b"A",
            None,
            &[ArgValue::new(1, Value::Int(0))],
            1,
            None,
            None,
        );
        let held = Arc::clone(&state.nodes.get(&a).expect("A").layer);
        state.apply_cg_parts(
            b"A",
            None,
            &[ArgValue::new(1, Value::Int(0))],
            1,
            None,
            None,
        );
        assert!(Arc::ptr_eq(&held, &state.nodes.get(&a).expect("A").layer));

        state.apply_cg_parts(
            b"A",
            None,
            &[
                ArgValue::new(1, Value::Int(256)),
                ArgValue::new(2, Value::Int(10)),
                ArgValue::new(3, Value::Int(12)),
            ],
            2,
            None,
            None,
        );
        let updated = &state.nodes.get(&a).expect("A").layer;
        assert_eq!(updated.alpha, 0);
        assert_eq!(updated.pending_alpha, 256);
        assert_eq!(updated.z, 10);
        assert_eq!(updated.transform.x, 12.0);
        assert_eq!(screen_layer_ids(&state.frame()), vec![b.display()]);
        state.on_event(&VmEvent::FrameEnd { frame: 2 });
        assert_eq!(state.nodes.get(&a).expect("A").layer.alpha, 256);
        assert_eq!(
            screen_layer_ids(&state.frame()),
            vec![b.display(), a.display()]
        );
    }

    #[test]
    fn window_and_windowinfo_match_0474_unicorn_vectors() {
        // reverse/evidence/p0_window_vectors.json (run_p0_window.py, real 0x458458 init and
        // WINDOW handler): every caption, alpha/E pair, size and default below is read from it.
        use crate::test_evidence::{get, int, ints, rows};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/p0_window_vectors.flat.tsv"
        ));
        let text = |path: &str| get(&evidence, path).trim_matches('"').to_string();
        let hex_bytes = |path: &str| -> Vec<u8> {
            let hex = text(path);
            assert!(hex.len() % 2 == 0, "{path}");
            (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex byte"))
                .collect()
        };
        let win_params = [
            "NO",
            "CAPTION",
            "A",
            "E",
            "X",
            "Y",
            "Z",
            "SX",
            "SY",
            "WSX",
            "WSY",
            "ACTIVE",
            "FULLSCREENBUTTON",
            "FULLSCREEN",
            "MINIMIZE",
            "MAXIMIZE",
            "MAXMODE",
            "MINMODE",
            "CLOSEMODE",
            "FLASH",
            "FLASHTIME",
            "CGID",
        ];
        let info_params = [
            "NO",
            "LET",
            "EXIST",
            "A",
            "E",
            "ACTIVE",
            "CAPTION",
            "X",
            "Y",
            "Z",
            "SX",
            "SY",
            "WSX",
            "WSY",
            "DISPLAYNO",
            "FULLSCREEN",
            "FULLSCREEN2",
            "MINIMIZE",
            "MAXMODE",
            "MINMODE",
            "CLOSEMODE",
        ];
        let mk = |name: &str, args: &[&str]| yu_format::yscm::Command {
            name: name.into(),
            argc: args.len() as u8,
            args: args
                .iter()
                .map(|a| yu_format::yscm::Arg {
                    name: (*a).into(),
                    flag: 0,
                    kind: 0,
                })
                .collect(),
        };
        let table = yu_format::yscm::CommandTable {
            version: 474,
            commands: vec![mk("WINDOW", &win_params), mk("WINDOWINFO", &info_params)],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        };
        let params = ParamTable::new(YscmTable::from_format(table).unwrap());
        let init_caption = hex_bytes("window_caption_ae_flash.init_caption_hex");
        let mut cfg = GfxConfig::new(Viewport::new(1024, 768));
        cfg.window_title = init_caption.clone();
        let mut state = GfxState::new(params, cfg);

        let wslot = |name: &str| win_params.iter().position(|p| *p == name).unwrap() as u8;
        let islot = |name: &str| info_params.iter().position(|p| *p == name).unwrap() as u8;
        let q = |st: &GfxState, no: i64, field: &str| {
            st.query_info(
                "WINDOWINFO",
                &[
                    ArgValue::new(islot("NO"), Value::Int(no)),
                    ArgValue::new(islot(field), Value::Int(1)),
                ],
            )
            .unwrap()
        };

        assert_eq!(q(&state, 0, "CAPTION"), Value::Str(init_caption));
        assert_eq!(q(&state, 0, "A"), Value::Int(256));
        assert_eq!(q(&state, 0, "E"), Value::Int(1));

        // Update CAPTION, "" -> " " fallback, A=0 leaves E=1, FLASH/FLASHTIME emit no diag.
        let updated_caption = hex_bytes("window_caption_ae_flash.updated_caption_hex");
        let (a0, e0) = (
            int(get(&evidence, "window_caption_ae_flash.a0_keeps_e1.A")),
            int(get(&evidence, "window_caption_ae_flash.a0_keeps_e1.E")),
        );
        state.apply_window(&[
            ArgValue::new(wslot("CAPTION"), Value::Str(updated_caption.clone())),
            ArgValue::new(wslot("NO"), Value::Int(0)),
            ArgValue::new(wslot("A"), Value::Int(a0)),
            ArgValue::new(wslot("FLASH"), Value::Int(5)),
            ArgValue::new(wslot("FLASHTIME"), Value::Int(250)),
        ]);
        assert!(state.diagnostics().is_empty(), "{:?}", state.diagnostics());
        assert_eq!(q(&state, 0, "CAPTION"), Value::Str(updated_caption));
        assert_eq!(q(&state, 0, "A"), Value::Int(a0));
        assert_eq!(q(&state, 0, "E"), Value::Int(e0));

        let fallback = text("window_caption_ae_flash.empty_caption_fallback");
        state.apply_window(&[
            ArgValue::new(wslot("NO"), Value::Int(0)),
            ArgValue::new(wslot("CAPTION"), Value::Str(Vec::new())),
        ]);
        assert_eq!(q(&state, 0, "CAPTION"), Value::Str(fallback.into_bytes()));

        // Partial SX / SY and aspect-preserving WSX / WSY.
        let after_sx = ints(get(
            &evidence,
            "window_sizing_and_constraints.after_sx_1280",
        ));
        state.apply_window(&[
            ArgValue::new(wslot("NO"), Value::Int(0)),
            ArgValue::new(wslot("SX"), Value::Int(after_sx[0])),
        ]);
        assert_eq!(q(&state, 0, "SX"), Value::Int(after_sx[0]));
        assert_eq!(q(&state, 0, "SY"), Value::Int(after_sx[1]));

        let after_sy = ints(get(&evidence, "window_sizing_and_constraints.after_sy_720"));
        state.apply_window(&[
            ArgValue::new(wslot("NO"), Value::Int(0)),
            ArgValue::new(wslot("SY"), Value::Int(after_sy[1])),
        ]);
        assert_eq!(q(&state, 0, "SX"), Value::Int(after_sy[0]));
        assert_eq!(q(&state, 0, "SY"), Value::Int(after_sy[1]));

        let wsx = ints(get(
            &evidence,
            "window_sizing_and_constraints.wsx_640_client_rect",
        ));
        state.apply_window(&[
            ArgValue::new(wslot("NO"), Value::Int(0)),
            ArgValue::new(wslot("WSX"), Value::Int(wsx[0])),
        ]);
        assert_eq!(q(&state, 0, "WSX"), Value::Int(wsx[0]));
        assert_eq!(q(&state, 0, "WSY"), Value::Int(wsx[1]));

        let wsy = ints(get(
            &evidence,
            "window_sizing_and_constraints.wsy_540_client_rect",
        ));
        state.apply_window(&[
            ArgValue::new(wslot("NO"), Value::Int(0)),
            ArgValue::new(wslot("WSY"), Value::Int(wsy[1])),
        ]);
        assert_eq!(q(&state, 0, "WSX"), Value::Int(wsy[0]));
        assert_eq!(q(&state, 0, "WSY"), Value::Int(wsy[1]));

        // Missing window 3 queries return 0 / "" with no error.
        let missing = "secondary_window_and_missing_queries.missing_win3";
        assert_eq!(
            q(&state, 3, "EXIST"),
            Value::Int(int(get(&evidence, &format!("{missing}.EXIST"))))
        );
        assert_eq!(
            q(&state, 3, "SX"),
            Value::Int(int(get(&evidence, &format!("{missing}.SX_int"))))
        );
        assert_eq!(
            q(&state, 3, "CAPTION"),
            Value::Str(text(&format!("{missing}.CAPTION_str")).into_bytes())
        );

        // New secondary window 1 defaults.
        let defaults = "secondary_window_and_missing_queries.new_win1_defaults";
        let field = |name: &str| int(get(&evidence, &format!("{defaults}.{name}")));
        let sub_caption = text(&format!("{defaults}.CAPTION"));
        state.apply_window(&[
            ArgValue::new(
                wslot("CAPTION"),
                Value::Str(sub_caption.clone().into_bytes()),
            ),
            ArgValue::new(wslot("NO"), Value::Int(1)),
        ]);
        assert_eq!(q(&state, 1, "EXIST"), Value::Int(field("EXIST")));
        assert_eq!(q(&state, 1, "SX"), Value::Int(field("SX")));
        assert_eq!(q(&state, 1, "SY"), Value::Int(field("SY")));
        assert_eq!(q(&state, 1, "A"), Value::Int(field("A")));
        assert_eq!(q(&state, 1, "E"), Value::Int(field("E")));
        assert_eq!(
            q(&state, 1, "CAPTION"),
            Value::Str(sub_caption.into_bytes())
        );
        assert_eq!(q(&state, 1, "CLOSEMODE"), Value::Int(field("CLOSEMODE")));
        assert_eq!(q(&state, 1, "MAXMODE"), Value::Int(field("MAXMODE")));
        assert_eq!(q(&state, 1, "MINMODE"), Value::Int(field("MINMODE")));
        assert!(state.diagnostics().is_empty(), "{:?}", state.diagnostics());
    }

    /// `p0_window_vectors_game.json` against the SDK run: WINDOW (caption, A/E, FLASH,
    /// SX/SY/WSX/WSY, window-0 constraints) and WINDOWINFO (defaults, secondary windows, missing
    /// window queries) are leaf-identical on the game build (handlers `0x44e4f0 -> 0x44f814`,
    /// `0x450130 -> 0x4514a8`, the 25 Win32 import slots paired by imported name, the window
    /// struct displacements their own twins).
    #[test]
    fn window_and_windowinfo_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/p0_window_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/p0_window_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/p0_window_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "3");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        assert_eq!(get(&diff, "twins.window"), get(&check, "handlers.87.game"));
        assert_eq!(
            get(&diff, "twins.windowinfo"),
            get(&check, "handlers.89.game")
        );
    }

    /// `p0_arg_range_vectors.json` `cg.float_args` (real `CG` handler `0x42041c` with type-2
    /// float records): every numeric keyword is an integer keyword, so the decoder truncates the
    /// double toward zero before the handler, which stores `X`/`Y` into the int64 fields
    /// (`img+0x60/0x68`; the harness reads the low dword, so `2500000000.0` shows as −1794967296)
    /// and `A` as the pending alpha (`100.6` → 100, `256.9` → 256).
    /// Both port paths are checked: the fast `E/A/X/Y/Z` path (`apply_cg_parts`) and the general
    /// one (`apply_cg_resolved` → `apply_layer_params`), each replaying the cumulative sequence.
    #[test]
    fn float_typed_integer_keywords_truncate_toward_zero() {
        use crate::test_evidence::{get, int, rows};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/p0_arg_range_vectors.flat.tsv"
        ));
        let cg_params = ["ID", "E", "A", "X", "Y", "Z", "SX", "SY", "MODE", "FILE"];
        let table = yu_format::yscm::CommandTable {
            version: 474,
            commands: vec![yu_format::yscm::Command {
                name: "CG".into(),
                argc: cg_params.len() as u8,
                args: cg_params
                    .iter()
                    .map(|a| yu_format::yscm::Arg {
                        name: (*a).into(),
                        flag: 0,
                        kind: 0,
                    })
                    .collect(),
            }],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        };
        let params = ParamTable::new(YscmTable::from_format(table).unwrap());
        let cases: [(&str, &str, f64); 11] = [
            ("X=28.7", "X", 28.7),
            ("X=-28.7", "X", -28.7),
            ("X=0.999", "X", 0.999),
            ("X=-0.999", "X", -0.999),
            ("X=2500000000.0", "X", 2.5e9),
            ("X=-2500000000.0", "X", -2.5e9),
            ("Y=7.5", "Y", 7.5),
            ("A=100.6", "A", 100.6),
            ("A=256.9", "A", 256.9),
            ("A=256.0", "A", 256.0),
            ("Z=10.5", "Z", 10.5),
        ];
        // The harness applies the sequence to one layer; the recorded x/y/pendA are cumulative.
        let mut fast = GfxState::new(params.clone(), GfxConfig::new(Viewport::new(1024, 768)));
        let id = add(&mut fast, "A", 256, 0);
        let mut slow = GfxState::new(params.clone(), GfxConfig::new(Viewport::new(1024, 768)));
        let slow_id = add(&mut slow, "A", 256, 0);
        for (label, kw, value) in cases {
            let base = format!("cg.float_args.{label}");
            assert_eq!(int(get(&evidence, &format!("{base}.ret"))), 0, "{label}");
            assert_eq!(
                get(&evidence, &format!("{base}.errors")).trim(),
                "[]",
                "{label}"
            );
            let slot = |n: &str| {
                params
                    .params("CG")
                    .unwrap()
                    .iter()
                    .position(|p| p.name == n)
                    .unwrap() as u8
            };
            fast.apply_cg_parts(
                b"A",
                None,
                &[ArgValue::new(slot(kw), Value::Float(value))],
                1,
                None,
                None,
            );
            slow.apply_cg_resolved(
                b"A",
                None,
                &[(std::rc::Rc::from(kw), EngineValue::Float(value), false)],
            );
            for (name, state, id) in [("fast", &fast, &id), ("general", &slow, &slow_id)] {
                let layer = &state.nodes[id].layer;
                let low_dword = |v: f64| (v as i64) as i32 as i64;
                assert_eq!(
                    low_dword(layer.transform.x),
                    int(get(&evidence, &format!("{base}.x"))),
                    "{label} ({name} path) x"
                );
                assert_eq!(
                    low_dword(layer.transform.y),
                    int(get(&evidence, &format!("{base}.y"))),
                    "{label} ({name} path) y"
                );
                assert_eq!(
                    i64::from(layer.pending_alpha),
                    int(get(&evidence, &format!("{base}.pendA"))),
                    "{label} ({name} path) pending alpha"
                );
                assert!(
                    state.diagnostics().is_empty(),
                    "{label} ({name}): {:?}",
                    state.diagnostics()
                );
            }
        }
    }

    #[test]
    fn non_normal_composite_uses_cropped_asset_origin() {
        let mut state = state();
        let path = LayerId::new(b"crop");
        state.create_image(&path, TextureRef::SolidBlack1x1, None);
        let mut layer = state.layer(&path).unwrap().clone();
        layer.blend = BlendMode::Add;
        layer.alpha = 256;
        let pixels = crate::surface::Texture {
            width: 2,
            height: 2,
            rgba: vec![
                10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 100, 110, 120, 255,
            ],
        };
        let asset = crate::FrozenAsset::from_pixels(
            std::rc::Rc::from(b"crop".as_slice()),
            std::rc::Rc::new(pixels),
        )
        .unwrap();
        let surface = crate::FrozenSurface::Asset(asset).copy_region(
            CopyRegion::Partial {
                x: Some(1),
                y: Some(0),
                x2: Some(1),
                y2: Some(1),
            },
            SizeU32 {
                width: 1,
                height: 2,
            },
        );
        let mut composite = crate::surface::composite::Composite::new(
            SizeU32 {
                width: 1,
                height: 2,
            },
            [0; 4],
        );
        composite
            .push(
                surface,
                SizeU32 {
                    width: 1,
                    height: 2,
                },
                0,
                0,
                &layer,
                false,
                TextureFilter::unknown(),
                None,
            )
            .unwrap();
        let output = composite
            .finish(&crate::surface::composite::PendingCache::default())
            .unwrap();
        assert_eq!(output.pixel(0, 0), Some([40, 50, 60, 255]));
        assert_eq!(output.pixel(0, 1), Some([100, 110, 120, 255]));
    }

    /// `merge_copy_vectors.json` `copy2_freeze` (real CGACT handler): `COPY2` copies the pixels
    /// into an immutable snapshot of ID2; overwriting, destroying or rebinding the ID source
    /// afterwards leaves the target unchanged.
    #[test]
    fn copy2_freezes_the_copy_independently_of_the_source() {
        use crate::test_evidence::{get, nested_u8, rows};
        use yu_rt::event::{ArgValue, Domain, VmEvent};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/merge_copy_vectors.flat.tsv"
        ));
        let params = ["ID", "ID2", "COPY", "COPY2"];
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![yu_format::yscm::Command {
                    name: "CGACT".into(),
                    argc: params.len() as u8,
                    args: params
                        .iter()
                        .map(|n| yu_format::yscm::Arg {
                            name: (*n).into(),
                            flag: u8::from(matches!(*n, "ID" | "ID2")),
                            kind: 0,
                        })
                        .collect(),
                }],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let v = nested_u8(get(&evidence, "copy2_freeze.copied_pixel"));
        let copied = [v[0], v[1], v[2], v[3]];
        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let a = add(&mut state, "A", 256, 0);
        let b = add(&mut state, "B", 256, 1);
        for (id, fill) in [(&a, copied), (&b, [1, 2, 3, 4])] {
            let l = Arc::make_mut(&mut state.nodes.get_mut(id).expect("layer").layer);
            l.fill = Some(fill);
            l.kind = LayerKind::Image {
                size: Some(SizeU32 {
                    width: 4,
                    height: 4,
                }),
            };
        }
        let slot = |n: &str| {
            table
                .params("CGACT")
                .unwrap()
                .iter()
                .position(|p| p.name == n)
                .unwrap() as u8
        };
        state.consume_events(&[VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CGACT".into(),
            args: vec![
                ArgValue::new(slot("ID"), Value::Str(b"A".to_vec())),
                ArgValue::new(slot("ID2"), Value::Str(b"B".to_vec())),
                ArgValue::new(slot("COPY2"), Value::Int(1)),
            ],
            script: None,
            pc: None,
        }]);
        let TextureRef::Snapshot(id) = state.nodes[&b].layer.texture else {
            panic!(
                "COPY2 must leave ID2 on a frozen snapshot: {:?}",
                state.nodes[&b].layer.texture
            );
        };
        let frozen = state
            .frozen_surface(id)
            .expect("frozen copy")
            .to_texture()
            .rgba;
        assert_eq!(frozen.chunks_exact(4).count(), 16);
        assert!(frozen.chunks_exact(4).all(|p| p == copied));
        let rebind = |state: &mut GfxState, texture: TextureRef, fill: Option<[u8; 4]>| {
            let l = Arc::make_mut(&mut state.nodes.get_mut(&a).expect("A").layer);
            l.texture = texture;
            l.fill = fill;
        };
        assert_eq!(
            get(&evidence, "copy2_freeze.source_overwrite_ignored"),
            "true"
        );
        rebind(&mut state, TextureRef::SolidBlack1x1, Some([0x99; 4]));
        assert_eq!(
            state
                .frozen_surface(id)
                .expect("frozen copy")
                .to_texture()
                .rgba,
            frozen
        );
        assert_eq!(
            get(&evidence, "copy2_freeze.source_destroy_ignored"),
            "true"
        );
        rebind(&mut state, TextureRef::None, None);
        assert_eq!(
            state
                .frozen_surface(id)
                .expect("frozen copy")
                .to_texture()
                .rgba,
            frozen
        );
        assert_eq!(
            get(&evidence, "copy2_freeze.same_name_rebind_ignored"),
            "true"
        );
        rebind(&mut state, TextureRef::SolidBlack1x1, Some([0x77; 4]));
        assert_eq!(
            state
                .frozen_surface(id)
                .expect("frozen copy")
                .to_texture()
                .rgba,
            frozen
        );
        assert_eq!(get(&evidence, "copy2_freeze.site_count"), "90");
    }

    /// `render_boundary_vectors.json` `copy2_*` (real CGACT COPY2): a region copy keeps the
    /// inclusive (X,Y)-(X2,Y2) window, clips the overhang to the source, copies a 1x1 layer
    /// whole, and a reversed region does not fault — the engine stores a degenerate size of
    /// `w = h = 0xfffffffe` (`x2 - x + 1` in u32) where the port produces a 1x1 copy of the
    /// clamped corner; no corpus site uses a reversed region.
    #[test]
    fn copy2_region_boundaries_match_0474_vectors() {
        use crate::test_evidence::{get, nested_u8, rows};
        use yu_rt::event::{ArgValue, Domain, VmEvent};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/render_boundary_vectors.flat.tsv"
        ));
        let params = ["ID", "ID2", "X", "Y", "X2", "Y2", "COPY2"];
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![yu_format::yscm::Command {
                    name: "CGACT".into(),
                    argc: params.len() as u8,
                    args: params
                        .iter()
                        .map(|n| yu_format::yscm::Arg {
                            name: (*n).into(),
                            flag: u8::from(matches!(*n, "ID" | "ID2")),
                            kind: 0,
                        })
                        .collect(),
                }],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        // The recorded result is the 2x2 window [P10, P11; P14, P15] of the ramp; the port's
        // uniform-fill source stands in for the ramp, so the window's top-left pixel is it.
        let v = nested_u8(get(&evidence, "copy2_same_layer_region.state.pixels"));
        let corner = [v[0], v[1], v[2], v[3]];
        assert_eq!(v.len(), 16, "a 2x2 window");
        let size_of = |key: &str| -> (u32, u32) {
            (
                get(&evidence, &format!("{key}.state.w")).parse().unwrap(),
                get(&evidence, &format!("{key}.state.h")).parse().unwrap(),
            )
        };
        let copy = |args: &[(i64, i64, i64, i64)], same_layer: bool| -> GfxState {
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
            let a = add(&mut state, "A", 256, 0);
            let b = add(&mut state, "B", 256, 1);
            for (id, fill) in [(&a, corner), (&b, [9; 4])] {
                let l = Arc::make_mut(&mut state.nodes.get_mut(id).expect("layer").layer);
                l.fill = Some(fill);
                l.kind = LayerKind::Image {
                    size: Some(SizeU32 {
                        width: 4,
                        height: 4,
                    }),
                };
            }
            let slot = |n: &str| {
                table
                    .params("CGACT")
                    .unwrap()
                    .iter()
                    .position(|p| p.name == n)
                    .unwrap() as u8
            };
            let mut ev = vec![
                ArgValue::new(slot("ID"), Value::Str(b"A".to_vec())),
                ArgValue::new(
                    slot("ID2"),
                    Value::Str(if same_layer { b"A" } else { b"B" }.to_vec()),
                ),
            ];
            for (x, y, x2, y2) in args {
                ev.push(ArgValue::new(slot("X"), Value::Int(*x)));
                ev.push(ArgValue::new(slot("Y"), Value::Int(*y)));
                ev.push(ArgValue::new(slot("X2"), Value::Int(*x2)));
                ev.push(ArgValue::new(slot("Y2"), Value::Int(*y2)));
            }
            ev.push(ArgValue::new(slot("COPY2"), Value::Int(1)));
            state.consume_events(&[VmEvent::DomainCall {
                frame: 1,
                domain: Domain::Graphics,
                name: "CGACT".into(),
                args: ev,
                script: None,
                pc: None,
            }]);
            state
        };
        for (key, region, same_layer) in [
            ("copy2_same_layer_region", [(2, 2, 3, 3)], true),
            ("copy2_overhang_clips_to_source", [(2, 2, 9, 9)], false),
        ] {
            let mut state = copy(&region, same_layer);
            let target = if same_layer {
                LayerId::new(b":/W0/A".to_vec())
            } else {
                LayerId::new(b":/W0/B".to_vec())
            };
            let TextureRef::Snapshot(id) = state.nodes[&target].layer.texture else {
                panic!("{key}: COPY2 leaves a frozen snapshot");
            };
            let tex = state.frozen_surface(id).expect("frozen copy").to_texture();
            assert_eq!((tex.width, tex.height), size_of(key), "{key}");
            assert!(
                tex.rgba.chunks_exact(4).all(|p| p == corner),
                "{key}: the (2,2) corner pixel everywhere"
            );
        }
        // 1x1 layers copy whole.
        let one = nested_u8(get(&evidence, "copy2_1x1.state.pixels"));
        let source_one = [one[0], one[1], one[2], one[3]];
        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let a = add(&mut state, "A", 256, 0);
        let b = add(&mut state, "B", 256, 1);
        for (id, fill) in [(&a, source_one), (&b, [1, 2, 3, 4])] {
            let l = Arc::make_mut(&mut state.nodes.get_mut(id).expect("layer").layer);
            l.fill = Some(fill);
            l.kind = LayerKind::Image {
                size: Some(SizeU32 {
                    width: 1,
                    height: 1,
                }),
            };
        }
        let slot = |n: &str| {
            table
                .params("CGACT")
                .unwrap()
                .iter()
                .position(|p| p.name == n)
                .unwrap() as u8
        };
        state.consume_events(&[VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CGACT".into(),
            args: vec![
                ArgValue::new(slot("ID"), Value::Str(b"A".to_vec())),
                ArgValue::new(slot("ID2"), Value::Str(b"B".to_vec())),
                ArgValue::new(slot("COPY2"), Value::Int(1)),
            ],
            script: None,
            pc: None,
        }]);
        let TextureRef::Snapshot(id) = state.nodes[&b].layer.texture else {
            panic!("copy2_1x1 onto B: COPY2 leaves a frozen snapshot");
        };
        let tex = state.frozen_surface(id).expect("copy").to_texture();
        assert_eq!((tex.width, tex.height), size_of("copy2_1x1"));
        assert_eq!(tex.rgba, source_one);

        assert_eq!(get(&evidence, "copy2_reversed_degenerate.fault"), "null");
        assert_eq!(
            (
                get(&evidence, "copy2_reversed_degenerate.w")
                    .parse::<u32>()
                    .unwrap(),
                get(&evidence, "copy2_reversed_degenerate.h")
                    .parse::<u32>()
                    .unwrap(),
            ),
            (0xffff_fffe, 0xffff_fffe),
            "the engine keeps the wrapped size; the port clamps to the corner pixel"
        );
        let state = copy(&[(3, 3, 0, 0)], false);
        let TextureRef::Snapshot(id) = state.nodes[&LayerId::new(b":/W0/B".to_vec())].layer.texture
        else {
            panic!("reversed region: COPY2 leaves a frozen snapshot");
        };
        let tex = state.frozen_surface(id).expect("frozen copy").to_texture();
        assert_eq!((tex.width, tex.height), (1, 1));
        assert!(state.diagnostics().is_empty(), "{:?}", state.diagnostics());
    }

    /// `ea_lifecycle_vectors.json` (real CG / CGACT handlers and the frame flush) and its
    /// game-build twin `ea_lifecycle_vectors_game.json` (handler `0x420900`, flush entry
    /// `0x426730`, release `0x43700c`, E/A fields +8 — every pair confirmed against the
    /// generated maps; `ea_lifecycle_vectors_game_diff.json`: all six cases identical): a repeated
    /// `CG[E=0]` in the same tick keeps the live E; a normal-image CGACT does not flush pending
    /// E/A; the frame flush applies the pending E/A of the whole tree in preorder and clears the
    /// flags; a group-ID CGACT flushes early; a FILE rebind keeps the pending values.
    #[test]
    fn ea_lifecycle_matches_0474_vectors() {
        use crate::test_evidence::{get, int, nested_u8, rows};
        use yu_rt::event::{ArgValue, Domain, VmEvent};
        for evidence in [
            rows(include_str!(
                "../../../../reverse/evidence/ea_lifecycle_vectors.flat.tsv"
            )),
            rows(include_str!(
                "../../../../reverse/evidence/ea_lifecycle_vectors_game.flat.tsv"
            )),
        ] {
            let command = |name: &str, params: &[&str]| yu_format::yscm::Command {
                name: name.into(),
                argc: params.len() as u8,
                args: params
                    .iter()
                    .map(|n| yu_format::yscm::Arg {
                        name: (*n).into(),
                        flag: u8::from(matches!(*n, "ID" | "ID2" | "FILE")),
                        kind: 0,
                    })
                    .collect(),
            };
            let table = ParamTable::new(
                YscmTable::from_format(yu_format::yscm::CommandTable {
                    version: 474,
                    commands: vec![
                        command("CG", &["ID", "E", "A", "FILE", "X", "Y", "Z", "SX", "SY"]),
                        command("CGACT", &["ID", "ID2", "SET", "RECTPAINT3"]),
                    ],
                    messages: Vec::new(),
                    key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
                })
                .unwrap(),
            );
            let slot = |cmd: &str, n: &str| {
                table
                    .params(cmd)
                    .unwrap()
                    .iter()
                    .position(|p| p.name == n)
                    .unwrap() as u8
            };
            let cgact = |state: &mut GfxState, args: &[(&str, Value)]| {
                let args: Vec<ArgValue> = args
                    .iter()
                    .map(|(k, v)| ArgValue::new(slot("CGACT", k), v.clone()))
                    .collect();
                state.consume_events(&[VmEvent::DomainCall {
                    frame: 1,
                    domain: Domain::Graphics,
                    name: "CGACT".into(),
                    args,
                    script: None,
                    pc: None,
                }]);
            };
            let cg = |state: &mut GfxState, id: &[u8], params: &[(&str, EngineValue)]| {
                state.apply_cg_resolved(
                    id,
                    None,
                    &params
                        .iter()
                        .map(|(k, v)| (std::rc::Rc::from(*k), v.clone(), false))
                        .collect::<Vec<_>>(),
                );
            };
            let intv = |v: i64| EngineValue::Int(v);
            let id = |name: &str| LayerId::new(format!(":/W0/{name}").into_bytes());

            // same_tick_repeated_e
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
            let a = add(&mut state, "A", 256, 0);
            for _ in 0..2 {
                cg(&mut state, b"A", &[("E", intv(0))]);
            }
            let layer = &state.nodes[&a].layer;
            assert_eq!(
                i64::from(layer.visible),
                int(get(&evidence, "same_tick_repeated_e.live_e"))
            );
            assert_eq!(
                i64::from(layer.pending_visible),
                int(get(&evidence, "same_tick_repeated_e.pending_e"))
            );
            assert_eq!(
                i64::from(layer.pending_visible_dirty),
                int(get(&evidence, "same_tick_repeated_e.flag"))
            );

            // normal_cgact_no_flush
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
            let a = add(&mut state, "A", 256, 0);
            cg(&mut state, b"A", &[("E", intv(0)), ("A", intv(128))]);
            cgact(
                &mut state,
                &[
                    ("ID", Value::Str(b"A".to_vec())),
                    ("SET", Value::Int(1)),
                    ("RECTPAINT3", Value::Int(1)),
                ],
            );
            let base = "normal_cgact_no_flush";
            let layer = &state.nodes[&a].layer;
            assert_eq!(
                i64::from(layer.pending_visible),
                int(get(&evidence, &format!("{base}.pending_e")))
            );
            assert_eq!(
                i64::from(layer.pending_visible_dirty),
                int(get(&evidence, &format!("{base}.pending_e_flag")))
            );
            assert_eq!(
                i64::from(layer.pending_alpha),
                int(get(&evidence, &format!("{base}.pending_a")))
            );
            assert_eq!(
                i64::from(layer.pending_alpha_dirty),
                int(get(&evidence, &format!("{base}.pending_a_flag")))
            );
            assert_eq!(
                i64::from(layer.visible),
                int(get(&evidence, &format!("{base}.live_e")))
            );
            assert_eq!(
                i64::from(layer.alpha),
                int(get(&evidence, &format!("{base}.live_a")))
            );

            // frame_flush_preorder and group_cgact_early_flush: A/ with children B and C.
            let tree = |state: &mut GfxState| {
                cg(
                    state,
                    b"A/",
                    &[
                        ("X", intv(0)),
                        ("Y", intv(0)),
                        ("SX", intv(2)),
                        ("SY", intv(2)),
                    ],
                );
                for name in ["B", "C"] {
                    let path = format!("A/{name}");
                    cg(
                        state,
                        path.as_bytes(),
                        &[
                            ("FILE", EngineValue::Str(b"img".to_vec())),
                            ("Z", intv(1)),
                            ("X", intv(0)),
                            ("Y", intv(0)),
                        ],
                    );
                }
            };
            let pending = |state: &mut GfxState, name: &str, e: Option<i64>, a: i64| {
                let path = if name == "A" {
                    "A/".to_string()
                } else {
                    format!("A/{name}")
                };
                let mut params = Vec::new();
                if let Some(e) = e {
                    params.push(("E", intv(e)));
                }
                params.push(("A", intv(a)));
                cg(state, path.as_bytes(), &params);
            };
            for (key, early) in [
                ("frame_flush_preorder", false),
                ("group_cgact_early_flush", true),
            ] {
                let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
                tree(&mut state);
                // The early-flush case starts with C's live E at 0 (the harness writes the field).
                if early {
                    cg(&mut state, b"A/C", &[("E", intv(0))]);
                    state.flush_pending_ea();
                }
                pending(&mut state, "A", Some(0), 128);
                pending(&mut state, "B", Some(0), 64);
                pending(&mut state, "C", None, 32);
                if early {
                    cgact(
                        &mut state,
                        &[
                            ("ID", Value::Str(b"A/".to_vec())),
                            ("RECTPAINT3", Value::Int(1)),
                        ],
                    );
                } else {
                    state.on_event(&VmEvent::FrameEnd { frame: 1 });
                }
                let order: Vec<String> = get(&evidence, &format!("{key}.order"))
                    .trim()
                    .trim_start_matches('[')
                    .trim_end_matches(']')
                    .split(',')
                    .map(|s| s.trim().trim_matches('"').to_string())
                    .collect();
                // The group-ID CGACT flushes the tree and then the group once more after its own operation.
                let expected_order: Vec<String> = if early {
                    vec!["A", "B", "C", "A"]
                } else {
                    vec!["A", "B", "C"]
                }
                .into_iter()
                .map(String::from)
                .collect();
                assert_eq!(order, expected_order, "{key}: preorder");
                for (i, name) in ["A", "B", "C"].iter().enumerate() {
                    let layer_path = if *name == "A" {
                        path::normalize(b"A/", None, true).path
                    } else {
                        path::normalize(format!("A/{name}").as_bytes(), None, false).path
                    };
                    let layer = &state.nodes[&layer_path].layer;
                    let base = format!("{key}.live.{i}");
                    assert_eq!(
                        i64::from(layer.visible),
                        int(get(&evidence, &format!("{base}.live_e"))),
                        "{key} {name} live E"
                    );
                    assert_eq!(
                        i64::from(layer.alpha),
                        int(get(&evidence, &format!("{base}.live_a"))),
                        "{key} {name} live A"
                    );
                    assert_eq!(
                        i64::from(layer.pending_visible_dirty),
                        int(get(&evidence, &format!("{base}.pending_e_flag"))),
                        "{key} {name} E flag"
                    );
                    assert_eq!(
                        i64::from(layer.pending_alpha_dirty),
                        int(get(&evidence, &format!("{base}.pending_a_flag"))),
                        "{key} {name} A flag"
                    );
                }
            }
            assert_eq!(
                get(&evidence, "frame_flush_preorder.pending_flags_cleared"),
                "true"
            );

            // file_rebind_keeps_pending
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
            let a = add(&mut state, "A", 256, 0);
            cg(&mut state, b"A", &[("E", intv(0)), ("A", intv(128))]);
            cg(
                &mut state,
                b"A",
                &[("FILE", EngineValue::Str(b"x".to_vec()))],
            );
            let layer = &state.nodes[&a].layer;
            assert_eq!(
                i64::from(layer.pending_visible),
                int(get(&evidence, "file_rebind_keeps_pending.pending_e"))
            );
            assert_eq!(
                i64::from(layer.pending_alpha),
                int(get(&evidence, "file_rebind_keeps_pending.pending_a"))
            );
            assert!(layer.pending_visible_dirty && layer.pending_alpha_dirty);
            assert_eq!(
                nested_u8(get(&evidence, "file_rebind_keeps_pending.new_pixels")),
                vec![0x21; 16],
                "the loader stub returns 0x21 pixels"
            );
            assert_eq!(get(&evidence, "cgend_release_path.buffer_kept"), "true");
            assert_eq!(int(get(&evidence, "cgend_release_path.refcount")), 1);
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/ea_lifecycle_vectors_game_diff.flat.tsv"
        ));
        for case in [
            "same_tick_repeated_e",
            "normal_cgact_no_flush",
            "frame_flush_preorder",
            "group_cgact_early_flush",
            "file_rebind_keeps_pending",
            "cgend_release_path",
        ] {
            assert_eq!(get(&diff, &format!("{case}.identical")), "true", "{case}");
        }
        assert_eq!(get(&diff, "identical_cases"), "6");
    }

    /// `ea_sequence_vectors.json` (real CG / CGACT / CGINFO handlers and the frame flush) and its
    /// game-build twin `ea_sequence_vectors_game.json` (CGINFO handler derived as the function
    /// after the mapped release function, CGEND as an instruction of the mapped sub-dispatcher,
    /// the CGINFO value-read site as an instruction of its mapped function;
    /// `ea_sequence_vectors_game_diff.json`: all nine scenarios identical): CGINFO reads the live
    /// E/A while a normal CGACT leaves the pending values alone; relative `A+=30` is based on the
    /// live alpha (two writes both give pending 230, CGINFO still 200, 230 after the flush); COPY
    /// keeps the target's pending E and takes the source's live alpha; `A`/`Z` writes on a missing
    /// layer create nothing and load nothing.
    /// `screen_copy_timing_vectors.json` (the real compositor and CGACT handler; the `--game`
    /// run is identical, 3/3 cases, 0 leaves): a layer-set CGACT (`ID=':/W0/'`) marks the set's
    /// canvas fully dirty, flushes the pending E/A of the root tree and composes the set
    /// synchronously (`0x421911` with `in_dl = 1`) before it resolves ID2 and runs COPY2; the
    /// frame-end compose (`0x408662`) passes `in_dl = 0` and leaves the root's flag7e at 1 where
    /// the CGACT compose leaves it at 0. The screen copy therefore holds the composition at the
    /// command after the flush: after `CG[ID=FG E=0]` the copy is the composition without FG
    /// (red, not the frame-end purple), and a RECTPAINT on FG is copied at once. The port
    /// flushes the pending E/A for a trailing-slash ID and snapshots the screen from the state
    /// at that point.
    #[test]
    fn screen_copy_reads_the_command_time_composition_after_the_flush() {
        use crate::test_evidence::{get, int, ints, rows};
        use yu_rt::event::{ArgValue, Domain, VmEvent};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/screen_copy_timing_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/screen_copy_timing_vectors_game.flat.tsv"
        ));
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/screen_copy_timing_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "identical_cases"), "3");
        assert_eq!(get(&diff, "differing_leaves"), "0");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        let normalized = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_map_normalized.flat.tsv"
        ));
        for (twin, key) in [
            ("classify", "code.pathnorm.generated"),
            ("lookup", "code.lookup.generated"),
            ("flush", "code.flush.generated"),
            ("compose", "paired.compose.game"),
            ("dirty", "code.dirty.generated"),
            ("cgact", "code.cgact.generated"),
        ] {
            assert_eq!(
                get(&diff, &format!("twins.{twin}")),
                get(&check, key),
                "{twin}"
            );
        }
        assert_eq!(get(&diff, "twins.copy2"), get(&normalized, "0x42bc48.game"));
        for case in ["hide_fg", "repaint_fg"] {
            let base = format!("{case}.");
            assert_eq!(
                get(&sdk, &format!("{base}key_steps")),
                r#"["classify","lookup","flush","compose(in_dl=1)","classify","lookup","copy2"]"#,
                "{case}"
            );
            assert_eq!(
                get(&sdk, &format!("{base}frame_end_steps")),
                r#"["compose(in_dl=0)"]"#
            );
            assert_eq!(int(get(&sdk, &format!("{base}root_flag7e_frame_end"))), 1);
            assert_eq!(int(get(&sdk, &format!("{base}root_flag7e_cgact"))), 0);
            assert_eq!(
                get(&sdk, &format!("{base}copy")),
                get(&sdk, &format!("{base}root_after_cgact")),
                "{case}: the copy is the composition made inside the CGACT"
            );
            assert_ne!(
                get(&sdk, &format!("{base}copy")),
                get(&sdk, &format!("{base}c1")),
                "{case}: the copy is not the frame-end buffer"
            );
            assert_eq!(
                get(&sdk, &format!("{base}copy")),
                get(&sdk, &format!("{base}copy2"))
            );
            assert_eq!(
                get(&sdk, &format!("{base}jobs_during_cgact.0.parent")),
                "\":/W0\""
            );
        }
        assert_eq!(ints(get(&sdk, "hide_fg.c1")), [128, 0, 128, 255]);
        assert_eq!(ints(get(&sdk, "hide_fg.copy")), [0, 0, 255, 255]);
        assert_eq!(int(get(&sdk, "hide_fg.fg_live_e")), 0);
        assert_eq!(ints(get(&sdk, "repaint_fg.copy")), [0, 128, 128, 255]);

        let command = |name: &str, params: &[&str]| yu_format::yscm::Command {
            name: name.into(),
            argc: params.len() as u8,
            args: params
                .iter()
                .map(|n| yu_format::yscm::Arg {
                    name: (*n).into(),
                    flag: u8::from(matches!(*n, "ID" | "ID2")),
                    kind: 0,
                })
                .collect(),
        };
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![
                    command("CG", &["ID", "E", "A", "Z"]),
                    command("CGACT", &["ID", "ID2", "SET", "COPY2", "RECTPAINT"]),
                ],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let slot = |cmd: &str, n: &str| {
            table
                .params(cmd)
                .unwrap()
                .iter()
                .position(|p| p.name == n)
                .unwrap() as u8
        };
        let cgact = |state: &mut GfxState, args: &[(&str, Value)]| {
            let args: Vec<ArgValue> = args
                .iter()
                .map(|(k, v)| ArgValue::new(slot("CGACT", k), v.clone()))
                .collect();
            state.consume_events(&[VmEvent::DomainCall {
                frame: 1,
                domain: Domain::Graphics,
                name: "CGACT".into(),
                args,
                script: None,
                pc: None,
            }]);
        };
        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let d = add(&mut state, "D", 256, -1);
        Arc::make_mut(&mut state.nodes.get_mut(&d).unwrap().layer).visible = false;
        let bg = add(&mut state, "BG", 256, 0);
        let fg = add(&mut state, "FG", 128, 1);
        state.apply_cg_resolved(
            b"FG",
            None,
            &[(std::rc::Rc::from("E"), EngineValue::Int(0), false)],
        );
        assert_eq!(i64::from(state.nodes[&fg].layer.pending_visible), 0);
        cgact(
            &mut state,
            &[
                ("ID", Value::Str(b":/W0/".to_vec())),
                ("ID2", Value::Str(b"D".to_vec())),
                ("COPY2", Value::Int(1)),
            ],
        );
        let layer = &state.nodes[&fg].layer;
        assert_eq!(
            i64::from(layer.visible),
            0,
            "the layer-set CGACT flushed pending E first"
        );
        assert_eq!(i64::from(layer.pending_visible_dirty), 0);
        let op = state.copy_log.last().expect("the copy op");
        assert!(
            matches!(op.source, CopySource::Screen(_)),
            "{:?}",
            op.source
        );
        assert_eq!(op.dest, d);
        let snapshot = state
            .screen_snapshots
            .get(&op.id)
            .expect("the screen snapshot taken at the command");
        let drawn: Vec<LayerId> = snapshot
            .replay_layers()
            .iter()
            .map(|l| l.id.clone())
            .collect();
        assert!(drawn.contains(&bg), "{drawn:?}");
        assert!(
            !drawn.contains(&fg),
            "the snapshot is composed after the flush: {drawn:?}"
        );
    }

    #[test]
    fn ea_sequence_matches_0474_vectors() {
        use crate::test_evidence::{get, int, nested_u8, rows};
        for evidence in [
            rows(include_str!(
                "../../../../reverse/evidence/ea_sequence_vectors.flat.tsv"
            )),
            rows(include_str!(
                "../../../../reverse/evidence/ea_sequence_vectors_game.flat.tsv"
            )),
        ] {
            let command = |name: &str, params: &[&str]| yu_format::yscm::Command {
                name: name.into(),
                argc: params.len() as u8,
                args: params
                    .iter()
                    .map(|n| yu_format::yscm::Arg {
                        name: (*n).into(),
                        flag: u8::from(matches!(*n, "ID" | "ID2" | "FILE")),
                        kind: 0,
                    })
                    .collect(),
            };
            let table = ParamTable::new(
                YscmTable::from_format(yu_format::yscm::CommandTable {
                    version: 474,
                    commands: vec![
                        command("CG", &["ID", "E", "A", "FILE", "Z", "X", "Y"]),
                        command("CGACT", &["ID", "ID2", "SET", "RECTPAINT3", "COPY"]),
                        command("CGINFO", &["ID", "E", "A"]),
                    ],
                    messages: Vec::new(),
                    key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
                })
                .unwrap(),
            );
            let slot = |cmd: &str, n: &str| {
                table
                    .params(cmd)
                    .unwrap()
                    .iter()
                    .position(|p| p.name == n)
                    .unwrap() as u8
            };
            let cgact = |state: &mut GfxState, args: &[(&str, Value)]| {
                let args: Vec<ArgValue> = args
                    .iter()
                    .map(|(k, v)| ArgValue::new(slot("CGACT", k), v.clone()))
                    .collect();
                state.consume_events(&[VmEvent::DomainCall {
                    frame: 1,
                    domain: Domain::Graphics,
                    name: "CGACT".into(),
                    args,
                    script: None,
                    pc: None,
                }]);
            };
            let cg = |state: &mut GfxState, id: &[u8], params: &[(&str, EngineValue, bool)]| {
                state.apply_cg_resolved(
                    id,
                    None,
                    &params
                        .iter()
                        .map(|(k, v, o)| (std::rc::Rc::from(*k), v.clone(), *o))
                        .collect::<Vec<_>>(),
                );
            };
            let info = |state: &GfxState, id: &[u8], field: &str| -> i64 {
                match state
                    .query_info(
                        "CGINFO",
                        &[
                            ArgValue::new(slot("CGINFO", "ID"), Value::Str(id.to_vec())),
                            ArgValue::new(slot("CGINFO", field), Value::Int(1)),
                        ],
                    )
                    .unwrap()
                {
                    Value::Int(v) => v,
                    other => panic!("{other:?}"),
                }
            };
            let intv = |v: i64| EngineValue::Int(v);

            // cg_cginfo_cgact_flush
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
            let a = add(&mut state, "A", 256, 0);
            cg(
                &mut state,
                b"A",
                &[("E", intv(0), false), ("A", intv(128), false)],
            );
            cgact(
                &mut state,
                &[
                    ("ID", Value::Str(b"A".to_vec())),
                    ("SET", Value::Int(0x8080)),
                    ("RECTPAINT3", Value::Int(1)),
                ],
            );
            let base = "cg_cginfo_cgact_flush";
            assert_eq!(
                info(&state, b"A", "E"),
                int(get(&evidence, &format!("{base}.before_flush.live_e")))
            );
            assert_eq!(
                info(&state, b"A", "A"),
                int(get(&evidence, &format!("{base}.before_flush.live_a")))
            );
            {
                let layer = &state.nodes[&a].layer;
                assert_eq!(
                    i64::from(layer.pending_visible),
                    int(get(&evidence, &format!("{base}.pending.pending_e")))
                );
                assert_eq!(
                    i64::from(layer.pending_visible_dirty),
                    int(get(&evidence, &format!("{base}.pending.pending_e_flag")))
                );
                assert_eq!(
                    i64::from(layer.pending_alpha),
                    int(get(&evidence, &format!("{base}.pending.pending_a")))
                );
                assert_eq!(
                    i64::from(layer.pending_alpha_dirty),
                    int(get(&evidence, &format!("{base}.pending.pending_a_flag")))
                );
            }
            state.on_event(&VmEvent::FrameEnd { frame: 1 });
            assert_eq!(
                info(&state, b"A", "E"),
                int(get(&evidence, &format!("{base}.after_flush.live_e")))
            );
            assert_eq!(
                info(&state, b"A", "A"),
                int(get(&evidence, &format!("{base}.after_flush.live_a")))
            );
            assert_eq!(
                get(&evidence, &format!("{base}.flush_order")).trim(),
                "[\"A\"]"
            );

            // relative_alpha_uses_live
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
            let a = add(&mut state, "A", 200, 0);
            for _ in 0..2 {
                cg(&mut state, b"A", &[("A", intv(30), true)]);
            }
            let base = "relative_alpha_uses_live";
            let layer = &state.nodes[&a].layer;
            assert_eq!(
                i64::from(layer.pending_alpha),
                int(get(
                    &evidence,
                    &format!("{base}.after_two_writes.pending_a")
                ))
            );
            assert_eq!(
                i64::from(layer.pending_alpha_dirty),
                int(get(
                    &evidence,
                    &format!("{base}.after_two_writes.pending_a_flag")
                ))
            );
            assert_eq!(
                i64::from(layer.alpha),
                int(get(&evidence, &format!("{base}.after_two_writes.live_a")))
            );
            assert_eq!(
                info(&state, b"A", "A"),
                int(get(&evidence, &format!("{base}.cginfo_before_flush")))
            );
            state.on_event(&VmEvent::FrameEnd { frame: 1 });
            assert_eq!(
                info(&state, b"A", "A"),
                int(get(&evidence, &format!("{base}.after_flush.live_a")))
            );
            assert_eq!(
                int(get(&evidence, &format!("{base}.after_flush.live_a"))),
                230
            );

            // cg_alpha_operator_matrix
            for i in 0.. {
                let base = format!("cg_alpha_operator_matrix.operators.{i}");
                if !evidence
                    .iter()
                    .any(|(path, _)| path == &format!("{base}.operator"))
                {
                    break;
                }
                let op = int(get(&evidence, &format!("{base}.operator"))) as u8;
                let expected = int(get(&evidence, &format!("{base}.pending_a")));
                let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
                let a = add(&mut state, "A", 200, 0);
                let mut arg =
                    ArgValue::new(slot("CG", "A"), Value::Int(if op == 2 { -30 } else { 30 }));
                arg.offset = matches!(op, 1 | 2);
                arg.compound = op;
                state.apply_cg_parts(b"A", None, &[arg], 1, None, None);
                assert_eq!(i64::from(state.nodes[&a].layer.pending_alpha), expected);
                assert_eq!(state.nodes[&a].layer.alpha, 200, "operator {op}");
            }
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
            let a = add(&mut state, "A", 200, 0);
            let mut arg = ArgValue::new(slot("CG", "A"), Value::Int(0));
            arg.compound = 4;
            state.apply_cg_parts(b"A", None, &[arg], 1, None, None);
            assert_eq!(i64::from(state.nodes[&a].layer.pending_alpha), 200);

            // copy_keeps_target_pending_e
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
            let a = add(&mut state, "A", 200, 0);
            let b = add(&mut state, "B", 256, 1);
            cg(&mut state, b"B", &[("E", intv(0), false)]);
            cgact(
                &mut state,
                &[
                    ("ID", Value::Str(b"A".to_vec())),
                    ("ID2", Value::Str(b"B".to_vec())),
                    ("COPY", Value::Int(1)),
                ],
            );
            let base = "copy_keeps_target_pending_e";
            let layer = &state.nodes[&b].layer;
            assert_eq!(
                i64::from(layer.pending_visible),
                int(get(&evidence, &format!("{base}.B.pending_e")))
            );
            assert_eq!(
                i64::from(layer.pending_visible_dirty),
                int(get(&evidence, &format!("{base}.B.pending_e_flag")))
            );
            assert_eq!(
                info(&state, b"B", "E"),
                nested_u8(get(&evidence, &format!("{base}.info_B")))[0] as i64
            );
            assert_eq!(
                info(&state, b"B", "A"),
                nested_u8(get(&evidence, &format!("{base}.info_B")))[1] as i64
            );
            assert_eq!(
                nested_u8(get(&evidence, &format!("{base}.B_pixels"))),
                nested_u8(get(&evidence, &format!("{base}.A_pixels"))),
                "the pixels come from the source"
            );
            assert_eq!(
                nested_u8(get(&evidence, &format!("{base}.A_pixels"))),
                [[1u8, 2, 3, 4]; 4].concat()
            );

            // cg_missing_layer_no_creation
            for i in 0.. {
                let base = format!("cg_missing_layer_no_creation.cases.{i}");
                if !evidence.iter().any(|(p, _)| p == &format!("{base}.return")) {
                    break;
                }
                assert_eq!(int(get(&evidence, &format!("{base}.return"))), 0);
                assert_eq!(
                    int(get(&evidence, &format!("{base}.loads"))),
                    0,
                    "no loader call"
                );
                let args = nested_u8(get(&evidence, &format!("{base}.args")));
                let mut params: Vec<(&str, EngineValue, bool)> = Vec::new();
                for &kw in &args[1..] {
                    // kw 2 = A, kw 5 = Z
                    params.push((if kw == 2 { "A" } else { "Z" }, intv(0), false));
                }
                let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
                let before = state.nodes.len();
                cg(&mut state, b"X", &params);
                assert_eq!(
                    state.nodes.len(),
                    before,
                    "{base}: A and Z do not create a node"
                );
                assert!(
                    state.preload_pending.is_empty(),
                    "{base}: nothing is loaded"
                );
            }
            assert_eq!(int(get(&evidence, "cgend_id_release_path.return")), 0);
            assert_eq!(
                int(get(&evidence, "cgend_id_release_path.refcount_after")),
                0
            );
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/ea_sequence_vectors_game_diff.flat.tsv"
        ));
        for case in [
            "cg_cginfo_cgact_flush",
            "relative_alpha_uses_live",
            "group_cgact_flushes_before_operation",
            "copy_keeps_target_pending_e",
            "file_rebind_keeps_pending",
            "resize_keeps_pending",
            "cg_alpha_operator_matrix",
            "cgend_id_release_path",
            "cg_missing_layer_no_creation",
        ] {
            assert_eq!(get(&diff, &format!("{case}.identical")), "true", "{case}");
        }
        assert_eq!(get(&diff, "identical_cases"), "9");
        // The handler twins the suite ran on are the generator-derived ones of the address check.
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        for (twins, derived) in [
            ("twins.cginfo", "derived.cginfo_handler.game"),
            ("twins.cgend", "derived.cgend_handler.game"),
            ("twins.info_read", "derived.cginfo_value_read.game"),
        ] {
            assert_eq!(get(&diff, twins), get(&check, derived), "{twins}");
        }
    }

    /// `cgact_command_vectors.json` (real CGACT handler): coordinates without an operation
    /// only look the layer up; with an operation they stay raw (a reversed region then writes
    /// nothing and leaves the transparency flag alone); only the highest-priority operation
    /// runs — `SIZE` beats `MEIDO` and `RECTPAINT3`, `MEIDO` beats `RECTPAINT3` — and a reversed
    /// `RECTPAINT3` writes nothing but sets the flag.
    #[test]
    fn cgact_command_vectors_match_0474_handler() {
        use crate::test_evidence::{get, int, nested_u8, rows};
        use yu_rt::event::{ArgValue, Domain, VmEvent};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/cgact_command_vectors.flat.tsv"
        ));
        let params = [
            "ID",
            "ID2",
            "SET",
            "X",
            "Y",
            "X2",
            "Y2",
            "SX",
            "SY",
            "SIZE",
            "MEIDO",
            "RECTPAINT3",
            "MERGE2",
            "COPY2",
        ];
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![yu_format::yscm::Command {
                    name: "CGACT".into(),
                    argc: params.len() as u8,
                    args: params
                        .iter()
                        .map(|n| yu_format::yscm::Arg {
                            name: (*n).into(),
                            flag: u8::from(matches!(*n, "ID" | "ID2")),
                            kind: 0,
                        })
                        .collect(),
                }],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let slot = |n: &str| {
            table
                .params("CGACT")
                .unwrap()
                .iter()
                .position(|p| p.name == n)
                .unwrap() as u8
        };
        let act = |state: &mut GfxState, args: &[(&str, Value)]| {
            let args: Vec<ArgValue> = args
                .iter()
                .map(|(k, v)| ArgValue::new(slot(k), v.clone()))
                .collect();
            state.consume_events(&[VmEvent::DomainCall {
                frame: 1,
                domain: Domain::Graphics,
                name: "CGACT".into(),
                args,
                script: None,
                pc: None,
            }]);
        };
        let fill = nested_u8(get(&evidence, "rectpaint3_reversed_region.pixels"))[..4]
            .try_into()
            .unwrap();
        let fresh = || {
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
            let a = add(&mut state, "A", 256, 0);
            let b = add(&mut state, "B", 256, 1);
            for id in [&a, &b] {
                let l = Arc::make_mut(&mut state.nodes.get_mut(id).expect("layer").layer);
                l.fill = Some(fill);
                l.kind = LayerKind::Image {
                    size: Some(SizeU32 {
                        width: 2,
                        height: 2,
                    }),
                };
            }
            (state, a, b)
        };
        let lookups = |path: &str| -> Vec<String> {
            get(&evidence, path)
                .trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split(',')
                .map(|s| s.trim().trim_matches('"').to_string())
                .collect()
        };
        let raw = [-5i64, 99, -7, 88];

        // clamp_without_operation: ID(A) X Y X2 Y2 — only a lookup, nothing else.
        let (mut state, a, _) = fresh();
        act(
            &mut state,
            &[
                ("ID", Value::Str(b"A".to_vec())),
                ("X", Value::Int(raw[0])),
                ("Y", Value::Int(raw[1])),
                ("X2", Value::Int(raw[2])),
                ("Y2", Value::Int(raw[3])),
            ],
        );
        assert_eq!(lookups("clamp_without_operation.lookups"), vec!["A"]);
        assert!(state.image_log.is_empty());
        assert!(
            state
                .diagnostics()
                .iter()
                .all(|d| d.severity != "Unimplemented"),
            "a no-op, not an unsupported command: {:?}",
            state.diagnostics()
        );

        // raw_reversed_region_with_operation: the coordinates stay raw and MERGE2 writes nothing.
        let (mut state, a, b) = fresh();
        act(
            &mut state,
            &[
                ("ID", Value::Str(b"A".to_vec())),
                ("ID2", Value::Str(b"B".to_vec())),
                ("X", Value::Int(raw[0])),
                ("Y", Value::Int(raw[1])),
                ("X2", Value::Int(raw[2])),
                ("Y2", Value::Int(raw[3])),
                ("MERGE2", Value::Int(1)),
            ],
        );
        let snapshots: Vec<Vec<i64>> = get(
            &evidence,
            "raw_reversed_region_with_operation.coordinate_snapshots",
        )
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split("],[")
        .map(|group| {
            group
                .split(',')
                .map(|v| v.parse().expect("coordinate"))
                .collect()
        })
        .collect();
        assert_eq!(
            snapshots.last().unwrap(),
            &raw.to_vec(),
            "the coordinates stay raw"
        );
        assert_eq!(
            int(get(&evidence, "raw_reversed_region_with_operation.flag7e")),
            0
        );
        assert!(!state.nodes[&a].layer.alpha_aware, "the flag stays clear");
        let _ = b;

        // size_is_terminal: SET + SIZE SX=4 SY=4 + MEIDO + RECTPAINT3 run SIZE only.
        let (mut state, a, _) = fresh();
        act(
            &mut state,
            &[
                ("ID", Value::Str(b"A".to_vec())),
                ("SET", Value::Int(0x00808080)),
                ("SIZE", Value::Int(1)),
                ("SX", Value::Int(4)),
                ("SY", Value::Int(4)),
                ("MEIDO", Value::Int(1)),
                ("RECTPAINT3", Value::Int(1)),
            ],
        );
        assert_eq!(lookups("size_is_terminal.lookups"), vec!["A"]);
        // The SIZE runs on the layer surface in place; nothing else leaves a trace.
        assert!(
            state.image_log.is_empty(),
            "no deferred operation: {:?}",
            state
                .image_log
                .iter()
                .map(|op| op.action.name())
                .collect::<Vec<_>>()
        );
        assert_eq!(
            state.nodes[&a].layer.image_size(),
            Some(SizeU32 {
                width: 4,
                height: 4
            }),
            "SIZE SX=4 SY=4"
        );
        assert!(
            !state.nodes[&a].layer.alpha_aware,
            "RECTPAINT3 never ran, so no flag"
        );

        // meido_is_terminal_over_rectpaint: SET + MEIDO + RECTPAINT3 run MEIDO only.
        let (mut state, a, _) = fresh();
        act(
            &mut state,
            &[
                ("ID", Value::Str(b"A".to_vec())),
                ("SET", Value::Int(0x00808080)),
                ("MEIDO", Value::Int(1)),
                ("RECTPAINT3", Value::Int(1)),
            ],
        );
        let ops: Vec<&str> = state.image_log.iter().map(|op| op.action.name()).collect();
        assert_eq!(ops, vec!["meido"], "only the MEIDO dispatcher");
        assert_eq!(
            state.nodes[&a].layer.image_size(),
            Some(SizeU32 {
                width: 2,
                height: 2
            })
        );
        assert!(
            !state.nodes[&a].layer.alpha_aware,
            "RECTPAINT3 never ran, so no flag"
        );

        // rectpaint3_reversed_region: pixels unchanged, flag set.
        let (mut state, a, _) = fresh();
        act(
            &mut state,
            &[
                ("ID", Value::Str(b"A".to_vec())),
                ("SET", Value::Int(0x00010203)),
                ("X", Value::Int(1)),
                ("Y", Value::Int(1)),
                ("X2", Value::Int(0)),
                ("Y2", Value::Int(0)),
                ("RECTPAINT3", Value::Int(1)),
            ],
        );
        assert_eq!(int(get(&evidence, "rectpaint3_reversed_region.flag7e")), 1);
        assert!(
            state.nodes[&a].layer.alpha_aware,
            "the flag follows the command"
        );
        assert!(state.diagnostics().is_empty(), "{:?}", state.diagnostics());
    }

    /// `cgact_command_vectors_game.json` against the SDK run: coordinate clamping with and
    /// without an operation, COPY2 ID→ID2, SIZE / MEIDO as terminal operations and RECTPAINT3's
    /// reversed region are identical on the game build (CGACT entry `0x426fd4 -> 0x426a20`, the
    /// coordinate probes and operation entry points paired through the maps; both harnesses run
    /// with the worker gate off, so SIZE keeps its allocation prefill).
    #[test]
    fn cgact_command_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/cgact_command_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/cgact_command_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/cgact_command_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "6");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        for (twin, name) in [("cgact", "cgact"), ("lookup", "lookup")] {
            let game = get(&check, &format!("code.{name}.generated"));
            let harness = get(&check, &format!("code.{name}.harness"));
            assert_eq!(get(&diff, &format!("twins.{twin}")), game, "{twin}");
            assert_eq!(
                game, harness,
                "{name}: the game harness constant is the mapped twin"
            );
        }
    }

    /// `render_frame_timing_vectors.json` `group_sxsy_early_commit_and_compose` (real `CG` on a
    /// group ID): `CG[ID='G/' SX=3]` flushes the pending E/A of the whole tree before the group
    /// is recomposed — the child's pending A=128 is live right after the command — and resizes
    /// the group to 3×2. The port's group `SX/SY` path calls the same flush
    /// (`flush_pending_ea`); the composed group pixel `(50,50,50,128)` is covered by the
    /// compositor vectors. The same file's `frame_skip_0x5b3600` is covered by the engine's
    /// `frame_skip_tests`: compose and present are skipped while the VM and flush continue.
    #[test]
    fn group_sxsy_commits_pending_ea_before_compose() {
        use crate::test_evidence::{get, int, nested_u8, rows};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/render_frame_timing_vectors.flat.tsv"
        ));
        let command = |name: &str, params: &[&str]| yu_format::yscm::Command {
            name: name.into(),
            argc: params.len() as u8,
            args: params
                .iter()
                .map(|n| yu_format::yscm::Arg {
                    name: (*n).into(),
                    flag: u8::from(*n == "ID"),
                    kind: 0,
                })
                .collect(),
        };
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![command("CG", &["ID", "E", "A", "X", "Y", "Z", "SX", "SY"])],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let mut state = GfxState::new(table, GfxConfig::new(Viewport::new(16, 16)));
        let cg = |state: &mut GfxState, id: &[u8], params: &[(&str, i64)]| {
            state.apply_cg_resolved(
                id,
                None,
                &params
                    .iter()
                    .map(|(k, v)| (std::rc::Rc::from(*k), EngineValue::Int(*v), false))
                    .collect::<Vec<_>>(),
            );
        };
        cg(&mut state, b"G/", &[("SX", 2), ("SY", 2), ("Z", 20)]);
        state.apply_cg_resolved(
            b"G/C",
            None,
            &[
                (
                    std::rc::Rc::from("FILE"),
                    EngineValue::Str(b"img".to_vec()),
                    false,
                ),
                (std::rc::Rc::from("SX"), EngineValue::Int(2), false),
                (std::rc::Rc::from("SY"), EngineValue::Int(2), false),
                (std::rc::Rc::from("Z"), EngineValue::Int(5), false),
            ],
        );
        let child = path::normalize(b"G/C", None, false).path;
        let group = path::normalize(b"G/", None, true).path;
        {
            let l = Arc::make_mut(&mut state.nodes.get_mut(&child).expect("child").layer);
            l.fill = Some([100, 100, 100, 255]);
            l.kind = LayerKind::Image {
                size: Some(SizeU32 {
                    width: 2,
                    height: 2,
                }),
            };
            l.alpha_aware = false;
            l.set_pending_alpha(128, false);
        }
        cg(&mut state, b"G/", &[("SX", 3)]);
        assert_eq!(
            i64::from(state.nodes[&child].layer.alpha),
            int(get(
                &evidence,
                "group_sxsy_early_commit_and_compose.child_live_alpha_after_cg"
            )),
            "the child's pending alpha is live right after the command"
        );
        assert!(!state.nodes[&child].layer.pending_alpha_dirty);
        let events = get(
            &evidence,
            "group_sxsy_early_commit_and_compose.events_during_cg_group_sx",
        );
        let flush = events.find("ea_flush_0x426c74").expect("flush event");
        let compose = events.find("compose_0x421911").expect("compose event");
        assert!(flush < compose, "the flush precedes the compose");
        let size = nested_u8(get(
            &evidence,
            "group_sxsy_early_commit_and_compose.group_size",
        ));
        assert_eq!(size, [3, 2]);
        assert_eq!(
            nested_u8(get(
                &evidence,
                "group_sxsy_early_commit_and_compose.group_pixel0"
            )),
            [50, 50, 50, 128],
            "the child at alpha 128 over the cleared group canvas"
        );
        assert_eq!(int(get(&evidence, "normal_frame.a_live_alpha")), 128);
        assert_eq!(int(get(&evidence, "frame_skip_0x5b3600.a_live_alpha")), 64);
        assert_eq!(int(get(&evidence, "frame_skip_0x5b3600.next_skip_flag")), 0);
    }

    /// `render_frame_timing_vectors_game.json` against the SDK run: every leaf identical (the
    /// frame loop on the game build — stage order, the rerun flag, E/A flush before compose, the
    /// blit pixel, the dirty-clear walk, the frame-skip case and the group `SX` early compose).
    #[test]
    fn frame_timing_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/render_frame_timing_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/render_frame_timing_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/render_frame_timing_vectors_game_diff.flat.tsv"
        ));
        for case in [
            "normal_frame",
            "rerun_flag_0x7e06c0",
            "frame_skip_0x5b3600",
            "group_sxsy_early_commit_and_compose",
        ] {
            assert_eq!(get(&diff, &format!("{case}.identical")), "true", "{case}");
        }
        assert_eq!(get(&diff, "identical_cases"), "4");
    }

    /// `render_residual_vectors_game.json` against the SDK run: the CGINFO COLOR cases are
    /// identical; the SAVE thumbnail differs only in the zlib-compressed size of the 112x84
    /// thumbnail (the 2014 image header copied into the slot carries the +8 field layout, so the
    /// compressed stream is one byte longer; the uncompressed layout `0x608 + w*h*4` and the
    /// pixels are the same). The diff report lists exactly those leaves.
    #[test]
    fn residual_vectors_on_the_game_build_differ_only_in_thumbnail_compression() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/render_residual_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/render_residual_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        let mut differing = Vec::new();
        for (path, value) in &sdk {
            let got = get(&game, path);
            if got != value {
                assert!(
                    path.starts_with("r6_save_thumbnail.euphoria_112x84.")
                        && (path.ends_with("compressed_len") || path.ends_with("total_slot_bytes")),
                    "{path}: {value} -> {got}"
                );
                differing.push(path.clone());
            }
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/render_residual_vectors_game_diff.flat.tsv"
        ));
        let mut listed = Vec::new();
        for (path, value) in &diff {
            if path.starts_with("leaves.") && path.ends_with(".path") {
                listed.push(value.trim_matches('"').to_string());
            }
        }
        listed.sort();
        differing.sort();
        assert_eq!(listed, differing);
        assert_eq!(differing.len(), 2);
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        assert_eq!(
            get(&diff, "twins.save_serializer"),
            get(&check, "paired.save_serializer.game")
        );
        assert_eq!(
            get(&diff, "twins.cginfo"),
            get(&check, "derived.cginfo_handler.game")
        );
    }

    /// `render_residual_vectors.json` `r6_cginfo_color` (real `CGINFO[COLOR]`): the packed
    /// `B | G<<8 | R<<16` of the layer pixel at (SET, SET2), transparent pixels included, and
    /// −1 outside the layer (negative, `x == w`, `y == h`) or when the layer sits elsewhere.
    #[test]
    fn cginfo_color_reads_packed_pixels_and_rejects_outside() {
        use crate::test_evidence::{get, int, rows};
        struct R6Sampler;
        impl TextureSampler for R6Sampler {
            fn size(&mut self, _: &TextureRef) -> Option<SizeU32> {
                Some(SizeU32 {
                    width: 2,
                    height: 2,
                })
            }
            fn sample(&mut self, _: &TextureRef, x: i64, y: i64) -> Option<[u8; 4]> {
                // BGRA (0x11,0x22,0x33,0), (0x44,0x55,0x66,0x80), (0x80,0x80,0x80,0),
                // (0xaa,0xbb,0xcc,0) as the port's RGBA.
                Some(match (x, y) {
                    (0, 0) => [0x33, 0x22, 0x11, 0x00],
                    (1, 0) => [0x66, 0x55, 0x44, 0x80],
                    (0, 1) => [0x80, 0x80, 0x80, 0x00],
                    (1, 1) => [0xcc, 0xbb, 0xaa, 0x00],
                    _ => [0, 0, 0, 0],
                })
            }
        }
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/render_residual_vectors.flat.tsv"
        ));
        let params = ["ID", "COLOR", "SET", "SET2"];
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![yu_format::yscm::Command {
                    name: "CGINFO".into(),
                    argc: params.len() as u8,
                    args: params
                        .iter()
                        .map(|n| yu_format::yscm::Arg {
                            name: (*n).into(),
                            flag: u8::from(*n == "ID"),
                            kind: 0,
                        })
                        .collect(),
                }],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let mut state = GfxState::new(table, GfxConfig::new(Viewport::new(16, 16)));
        let id = add(&mut state, "L", 256, 0);
        let l = Arc::make_mut(&mut state.nodes.get_mut(&id).expect("layer").layer);
        l.kind = LayerKind::Image {
            size: Some(SizeU32 {
                width: 2,
                height: 2,
            }),
        };
        l.transform.x = 0.0;
        l.transform.y = 0.0;
        let slot = |n: &str| {
            state
                .params
                .params("CGINFO")
                .unwrap()
                .iter()
                .position(|p| p.name == n)
                .unwrap() as u8
        };
        let q = |state: &GfxState, x: i64, y: i64| {
            state
                .query_info_with(
                    "CGINFO",
                    &[
                        yu_rt::event::ArgValue {
                            slot: slot("ID"),
                            value: Value::Str(b"L".to_vec()),
                            offset: false,
                            compound: 0,
                            reference: None,
                        },
                        yu_rt::event::ArgValue {
                            slot: slot("COLOR"),
                            value: Value::Int(1),
                            offset: false,
                            compound: 0,
                            reference: None,
                        },
                        yu_rt::event::ArgValue {
                            slot: slot("SET"),
                            value: Value::Int(x),
                            offset: false,
                            compound: 0,
                            reference: None,
                        },
                        yu_rt::event::ArgValue {
                            slot: slot("SET2"),
                            value: Value::Int(y),
                            offset: false,
                            compound: 0,
                            reference: None,
                        },
                    ],
                    Some(&mut R6Sampler),
                )
                .unwrap()
        };
        let base = "r6_cginfo_color";
        let query = |name: &str| -> (i64, i64) {
            let (x, y) = get(&evidence, &format!("{base}.{name}.query"))
                .trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split_once(',')
                .expect("pair");
            (x.trim().parse().unwrap(), y.trim().parse().unwrap())
        };
        let _ = int(get(&evidence, &format!("{base}.in_0_0.value")));
        for name in [
            "in_0_0",
            "in_1_0",
            "in_0_1_transparent_grey",
            "in_1_1",
            "oob_neg_x",
            "oob_neg_y",
            "oob_x_eq_w",
            "oob_y_eq_h",
        ] {
            let (x, y) = query(name);
            let expected = int(get(&evidence, &format!("{base}.{name}.value")));
            match q(&state, x, y) {
                Value::Int(v) => assert_eq!(v, expected, "{name} at ({x},{y})"),
                other => panic!("{name}: {other:?}"),
            }
        }
        assert_eq!(
            int(get(&evidence, &format!("{base}.world_offset_10_20.value"))),
            -1
        );
        assert_eq!(
            get(
                &evidence,
                "r6_save_thumbnail.tiny_2x2.pixels_byte_identical"
            ),
            "true"
        );
        assert_eq!(
            get(
                &evidence,
                "r6_save_thumbnail.euphoria_112x84.pixels_byte_identical"
            ),
            "true"
        );
    }

    /// `render_dirty_vectors.json` (real dirty propagation `0x408320` / `0x426b68`) and its
    /// game-build twin `render_dirty_vectors_game.json` (`0x408670` / `0x426628`, every
    /// displacement from the generated maps; `render_dirty_vectors_game_diff.json`: all eight
    /// cases identical): a touched layer marks its parent with the child's inclusive rect
    /// `[x, y, x+w-1, y+h-1]` (not clipped, a negative origin kept) unless the child starts
    /// outside the parent, in which case the parent is skipped; the union of two children is
    /// their bounding box; an ancestor above the parent takes the parent's whole bounds when
    /// the parent starts inside it, and is skipped otherwise; `touch` marks the node's subtree
    /// flag, not the node's own. The port recomposes every frame instead of tracking dirty
    /// rects, so this pins the rule as a reference only.
    #[test]
    fn dirty_rect_propagation_reference_matches_0474_and_the_game_build() {
        use crate::test_evidence::{get, int, ints, rows};
        for evidence in [
            rows(include_str!(
                "../../../../reverse/evidence/render_dirty_vectors.flat.tsv"
            )),
            rows(include_str!(
                "../../../../reverse/evidence/render_dirty_vectors_game.flat.tsv"
            )),
        ] {
            #[derive(Clone, Copy, Debug, PartialEq)]
            struct Rect {
                x: i32,
                y: i32,
                x2: i32,
                y2: i32,
            }
            impl Rect {
                fn valid(self) -> bool {
                    self.x2 >= self.x
                        && self.y2 >= self.y
                        && !(self.x == 0 && self.y == 0 && self.x2 == 0 && self.y2 == 0)
                }
                fn union(self, o: Self) -> Self {
                    Self {
                        x: self.x.min(o.x),
                        y: self.y.min(o.y),
                        x2: self.x2.max(o.x2),
                        y2: self.y2.max(o.y2),
                    }
                }
            }
            /// `0x408320`: the parent's dirty rect from a child at `(cx, cy)` sized `(cw, ch)`.
            fn propagate(
                parent: Rect,
                existing: Option<Rect>,
                cx: i32,
                cy: i32,
                cw: i32,
                ch: i32,
            ) -> Option<Rect> {
                let inside_x = parent.x2 - parent.x + 1;
                let inside_y = parent.y2 - parent.y + 1;
                if cx >= inside_x || cy >= inside_y {
                    return existing;
                }
                let child = Rect {
                    x: cx,
                    y: cy,
                    x2: cx + cw - 1,
                    y2: cy + ch - 1,
                };
                Some(existing.map_or(child, |e| e.union(child)))
            }
            let recorded = |path: &str| -> Rect {
                let v = ints(get(&evidence, path));
                Rect {
                    x: v[0] as i32,
                    y: v[1] as i32,
                    x2: v[2] as i32,
                    y2: v[3] as i32,
                }
            };
            let valid = |path: &str| ints(get(&evidence, path))[0] == 1;
            let bounds = Rect {
                x: 0,
                y: 0,
                x2: 7,
                y2: 7,
            };
            for (case, cx, cy) in [
                ("child_inside", 2, 3),
                ("overhang_not_clipped", 6, 6),
                ("outside_start_skipped", 8, 0),
                ("negative_origin_kept", -2, 1),
            ] {
                let got = propagate(bounds, None, cx, cy, 4, 4);
                assert_eq!(got.is_some(), valid(&format!("{case}.valid")), "{case}");
                if let Some(got) = got {
                    assert_eq!(got, recorded(&format!("{case}.rect")), "{case}");
                    assert_eq!(
                        ints(get(&evidence, &format!("{case}.count"))),
                        [1],
                        "{case}"
                    );
                } else {
                    assert_eq!(
                        ints(get(&evidence, &format!("{case}.count"))),
                        [0],
                        "{case}: skipped"
                    );
                }
            }
            let union = propagate(bounds, propagate(bounds, None, 2, 3, 4, 4), 1, 5, 2, 2).unwrap();
            assert_eq!(union, recorded("two_children_union.rect"));
            // Ancestors above the parent take the parent's own bounds.
            let parent_at = |px: i32, py: i32| Rect {
                x: px,
                y: py,
                x2: px + 15,
                y2: py + 15,
            };
            let grandparent = Rect {
                x: 0,
                y: 0,
                x2: 31,
                y2: 31,
            };
            for (case, px, py, cx, cy) in [
                ("ancestor_uses_own_bounds", 2, 3, 1, 1),
                ("ancestor_outside_skipped", 100, 50, 2, 3),
            ] {
                let parent = parent_at(px, py);
                let child = propagate(parent, None, cx, cy, 4, 4).unwrap();
                assert_eq!(
                    child,
                    recorded(&format!("{case}.parent.rect")),
                    "{case} parent"
                );
                let grand = propagate(grandparent, None, px, py, 16, 16);
                assert_eq!(
                    grand.is_some(),
                    valid(&format!("{case}.grandparent.valid")),
                    "{case}"
                );
                if let Some(grand) = grand {
                    assert_eq!(
                        grand,
                        recorded(&format!("{case}.grandparent.rect")),
                        "{case} grandparent"
                    );
                }
            }
            assert_eq!(
                ints(get(
                    &evidence,
                    "touch_marks_node_and_ancestors.parent.subtree"
                )),
                [1]
            );
            assert_eq!(
                ints(get(
                    &evidence,
                    "touch_marks_node_and_ancestors.child.subtree"
                )),
                [0]
            );
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/render_dirty_vectors_game_diff.flat.tsv"
        ));
        for case in [
            "child_inside",
            "overhang_not_clipped",
            "outside_start_skipped",
            "negative_origin_kept",
            "two_children_union",
            "ancestor_uses_own_bounds",
            "ancestor_outside_skipped",
            "touch_marks_node_and_ancestors",
        ] {
            assert_eq!(get(&diff, &format!("{case}.identical")), "true", "{case}");
        }
        assert_eq!(get(&diff, "identical_cases"), "8");
    }

    /// `reverse/evidence/p1_word_font_math_win_vectors.json` (real `FONTINFO` `0x43d104` and
    /// `WINDOWINFO` `0x450130`): the current text style reads back SX 24 / SY 26 / COLOR
    /// 0xABCDEF / COLOR2 0x123456 / ANTIALIASING 1; the main window exists, is visible and
    /// active at the 1024x768 viewport, not fullscreen with the global FULLSCREEN2 flag on (the
    /// harness writes it), and a window that was never created does not exist.
    #[test]
    fn fontinfo_and_windowinfo_match_0474_vectors() {
        use crate::test_evidence::{get, int, rows};
        use yu_rt::event::ArgValue;
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/p1_word_font_math_win_vectors.flat.tsv"
        ));
        let command = |name: &str, params: &[&str]| yu_format::yscm::Command {
            name: name.into(),
            argc: params.len() as u8,
            args: params
                .iter()
                .map(|n| yu_format::yscm::Arg {
                    name: (*n).into(),
                    flag: 0,
                    kind: 0,
                })
                .collect(),
        };
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![
                    command(
                        "FONTINFO",
                        &["NO", "ANTIALIASING", "COLOR", "COLOR2", "SX", "SY", "LET"],
                    ),
                    command(
                        "WINDOWINFO",
                        &[
                            "NO",
                            "EXIST",
                            "E",
                            "ACTIVE",
                            "SX",
                            "SY",
                            "FULLSCREEN",
                            "FULLSCREEN2",
                            "LET",
                        ],
                    ),
                ],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(1024, 768)));
        let slot = |cmd: &str, n: &str| {
            table
                .params(cmd)
                .unwrap()
                .iter()
                .position(|p| p.name == n)
                .unwrap() as u8
        };
        state.style.size_x = 24;
        state.style.size_y = 26;
        state.style.color = 0xab_cdef;
        state.style.color2 = Some(0x12_3456);
        state.style.antialias = true;
        // The harness writes the global FULLSCREEN = 0 / FULLSCREEN2 = 1 flags; the port keeps
        // them per window.
        state
            .windows
            .entry(0)
            .or_insert_with(|| WindowState::new(0, None))
            .fullscreen_button = 1;
        for (field, flag) in [
            ("ANTIALIASING", "ANTIALIASING"),
            ("COLOR", "COLOR"),
            ("COLOR2", "COLOR2"),
            ("SX", "SX"),
            ("SY", "SY"),
        ] {
            let base = format!("p1_3_fontinfo.{field}");
            let value = match state
                .query_info(
                    "FONTINFO",
                    &[ArgValue::new(slot("FONTINFO", flag), Value::Int(1))],
                )
                .unwrap()
            {
                Value::Int(v) => v,
                other => panic!("{field}: {other:?}"),
            };
            assert_eq!(
                value,
                int(get(&evidence, &format!("{base}.val"))),
                "FONTINFO {field}"
            );
            assert_eq!(int(get(&evidence, &format!("{base}.ret"))), 0);
        }
        for (key, no, flag) in [
            ("exist_win0", 0, "EXIST"),
            ("exist_win1_missing", 1, "EXIST"),
            ("e_win0", 0, "E"),
            ("active_win0", 0, "ACTIVE"),
            ("sx_win0", 0, "SX"),
            ("sy_win0", 0, "SY"),
            ("fullscreen_win0", 0, "FULLSCREEN"),
            ("fullscreen2_win0", 0, "FULLSCREEN2"),
        ] {
            let base = format!("p1_4_windowinfo.{key}");
            let value = match state
                .query_info(
                    "WINDOWINFO",
                    &[
                        ArgValue::new(slot("WINDOWINFO", "NO"), Value::Int(no)),
                        ArgValue::new(slot("WINDOWINFO", flag), Value::Int(1)),
                    ],
                )
                .unwrap()
            {
                Value::Int(v) => v,
                other => panic!("{key}: {other:?}"),
            };
            assert_eq!(
                value,
                int(get(&evidence, &format!("{base}.val"))),
                "WINDOWINFO {flag} on window {no}"
            );
        }
    }

    /// `reverse/evidence/load_command_vectors.json` `image_load` (real `LOAD[ID]` on a layer):
    /// the saved image replaces the layer's pixels and size (2x2 here), the pending E/A flags
    /// are clear afterwards, the saved header's E/A bytes are not applied, and other layers are
    /// untouched. `variable_load` restores a variable from the payload while the task's runtime
    /// state (pc, IF/LOOP/GOSUB depths, waits, text pointer, KEYLAST/MOUSELAST, MENU code) stays
    /// as it was — in the port `LOAD` is a save-domain event that writes variables only.
    #[test]
    fn load_image_layer_matches_0474_vectors() {
        use crate::test_evidence::{get, int, ints, nested_u8, rows};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/load_command_vectors.flat.tsv"
        ));
        assert_eq!(int(get(&evidence, "image_load.return")), 0);
        let size = nested_u8(get(&evidence, "image_load.size"));
        let pixels = nested_u8(get(&evidence, "image_load.pixels"));
        assert_eq!(pixels.len(), 16, "a 2x2 BGRA image");
        let mut state = state();
        let a = add(&mut state, "A", 256, 0);
        let b = add(&mut state, "B", 256, 1);
        {
            let la = Arc::make_mut(&mut state.nodes.get_mut(&a).expect("A").layer);
            la.set_pending_alpha(128, false);
            la.set_pending_visible(false);
            let lb = Arc::make_mut(&mut state.nodes.get_mut(&b).expect("B").layer);
            lb.fill = Some([5, 6, 7, 8]);
        }
        let before_b = (*state.nodes[&b].layer).clone();
        assert!(state.set_layer_asset(
            &a,
            b"load:x.sd:0:A".to_vec(),
            SizeU32 {
                width: u32::try_from(size[0]).unwrap(),
                height: u32::try_from(size[1]).unwrap(),
            },
        ));
        let la = &state.nodes[&a].layer;
        assert_eq!(
            la.image_size(),
            Some(SizeU32 {
                width: u32::try_from(size[0]).unwrap(),
                height: u32::try_from(size[1]).unwrap(),
            })
        );
        assert_eq!(ints(get(&evidence, "image_load.size")), vec![2, 2]);
        assert_eq!(
            i64::from(la.visible),
            int(get(&evidence, "image_load.live_e"))
        );
        assert_eq!(
            i64::from(la.alpha),
            int(get(&evidence, "image_load.live_a"))
        );
        assert_eq!(
            i64::from(la.pending_visible_dirty),
            int(get(&evidence, "image_load.pending_e_flag"))
        );
        assert_eq!(
            i64::from(la.pending_alpha_dirty),
            int(get(&evidence, "image_load.pending_a_flag"))
        );
        assert_eq!(
            get(&evidence, "image_load.saved_header_e_a_ignored"),
            "true"
        );
        assert_eq!(get(&evidence, "image_load.other_layer_unchanged"), "true");
        assert_eq!(before_b, *state.nodes[&b].layer, "layer B untouched");
        let base = "image_load.unchanged_runtime_state";
        for (key, value) in [
            ("pc", 256),
            ("if_depth", 3),
            ("loop_depth", 4),
            ("gosub_depth", 2),
            ("wait_frames", 9),
            ("wait_deadline", 1234),
            ("text_68", 7),
            ("keylast", 65),
            ("mouselast", 1),
            ("menu_code", 99),
        ] {
            assert_eq!(int(get(&evidence, &format!("{base}.{key}"))), value);
            assert_eq!(
                int(get(
                    &evidence,
                    &format!("variable_load.unchanged_runtime_state.{key}")
                )),
                value
            );
        }
        assert_eq!(int(get(&evidence, "variable_load.restored_int")), 0x123456);
    }

    /// `load_command_vectors_game.json` against the SDK run: LOAD[ID] rebuilding a layer from
    /// the slot's 0x600-byte image header (size, pixels, live E/A, cleared pending flags, the
    /// other layer untouched, the saved E/A ignored) and the variable restore with the runtime
    /// state untouched are identical on the game build (LOAD handler `0x43f52c -> 0x440208`,
    /// every file-I/O stub paired by the handler's own call order; the 2014 image layout reads
    /// w/h/alpha/E at +8).
    #[test]
    fn load_command_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/load_command_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/load_command_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/load_command_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "2");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        assert_eq!(get(&diff, "twins.load"), get(&check, "handlers.40.game"));
    }
}

#[cfg(test)]
mod p3_static_dynamic_tests {
    use super::*;
    use crate::test_evidence::{get, int, ints, nested_u8, rows};
    use yu_rt::tables::YscmTable;

    const CGACT_KEYWORDS: &str = "ID ID2 ID3 ID4 Z2 SET SET2 SETSTR X Y X2 Y2 SX SY FX FY FX2 FY2 FSX FSY SIZE SIZE2 SIZE3 SIZE4 SIZE5 ROTATION ROTATION2 SAIDO MEIDO SEPIA MERGE MERGE2 TRANSITION TRANSITION2 XOR AND TRIM RESIZE AKARUSA MONO VERTICAL HORIZONTAL MOSAIC BLUR BLUR2 BLUR3 BLUR4 DIFFUSION RASTER RASTER2 RASTER3 REVERSE RECTPAINT RECTPAINT2 RECTPAINT3 WHIRLPOOL BNO TEXT COPY COPY2 SWAP SWAP2 TEXCOPY";
    const CG_KEYWORDS: &str = "ID E A X Y Z SX SY TSX TSY MIPMAP TEX DXBUF DXDRAW FX FY FBX FBY FRX FRY FRZ FCX FCY FSD FMD FQU FID F REMALLOC FILE RID MID MFILE T TID TA MODE CASH LINT LINT2";

    fn table() -> ParamTable {
        let command = |name: &str, words: &str| {
            let params: Vec<&str> = words.split(' ').collect();
            yu_format::yscm::Command {
                name: name.into(),
                argc: params.len() as u8,
                args: params
                    .iter()
                    .map(|n| yu_format::yscm::Arg {
                        name: (*n).into(),
                        flag: u8::from(matches!(*n, "ID" | "FILE" | "RID" | "MID" | "TID")),
                        kind: 0,
                    })
                    .collect(),
            }
        };
        ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![command("CG", CG_KEYWORDS), command("CGACT", CGACT_KEYWORDS)],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        )
    }

    fn state() -> GfxState {
        let mut state = GfxState::new(table(), GfxConfig::new(Viewport::new(16, 16)));
        state.set_asset_size(
            b"img",
            SizeU32 {
                width: 2,
                height: 2,
            },
        );
        state.set_asset_size(
            b"other",
            SizeU32 {
                width: 2,
                height: 2,
            },
        );
        state
    }

    fn name(text: &str) -> std::rc::Rc<str> {
        std::rc::Rc::from(text)
    }

    fn cg(state: &mut GfxState, id: &[u8], params: &[(&str, EngineValue)]) {
        state.apply_cg_resolved(
            id,
            None,
            &params
                .iter()
                .map(|(k, v)| (name(k), v.clone(), false))
                .collect::<Vec<_>>(),
        );
    }

    fn layer_path(name: &str) -> LayerId {
        path::normalize(name.as_bytes(), None, false).path
    }

    fn has_diag(state: &GfxState, code: &str) -> bool {
        state.diagnostics().iter().any(|d| d.code == code)
    }

    #[test]
    fn p3_cg_vectors_match_0474_handler() {
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/p3_cg_vectors.flat.tsv"
        ));
        assert_eq!(
            int(get(&evidence, "creation.file_missing_z.ret")),
            4294967295
        );
        assert_eq!(
            ints(get(&evidence, "creation.file_missing_z.errors")),
            vec![100240]
        );
        assert_eq!(
            get(&evidence, "creation.file_missing_z.layer.exists"),
            "false"
        );
        assert_eq!(
            nested_u8(get(&evidence, "creation.empty_file.layer.pixels")),
            vec![128, 128, 128, 0]
        );
        assert_eq!(get(&evidence, "creation.empty_file.loader_calls"), "[]");
        assert_eq!(int(get(&evidence, "creation.empty_file.layer.w")), 1);
        assert_eq!(int(get(&evidence, "creation.empty_file.layer.h")), 1);
        assert_eq!(get(&evidence, "file_rebind.pending_preserved"), "true");
        for field in ["pending_e", "pending_e_flag", "pending_a", "pending_a_flag"] {
            assert_eq!(
                int(get(&evidence, &format!("file_rebind.before.{field}"))),
                int(get(&evidence, &format!("file_rebind.after.{field}"))),
                "{field}: FILE rebind preserves pending state"
            );
        }
        assert_eq!(get(&evidence, "rid.ret"), "0");
        assert_eq!(get(&evidence, "rid.same_image_object"), "true");
        assert_eq!(get(&evidence, "rid.same_buffer"), "true");
        assert_eq!(int(get(&evidence, "rid.a.refcount")), 2);
        assert_eq!(int(get(&evidence, "rid.b.refcount")), 2);
        for (op, pending) in [(0, 30), (1, 230), (2, 170), (3, 256), (4, 6)] {
            let base = format!("alpha_operators.operators.op_{op}");
            assert_eq!(int(get(&evidence, &format!("{base}.live_a"))), 200);
            assert_eq!(
                int(get(&evidence, &format!("{base}.pending_a"))),
                pending,
                "A operator {op}"
            );
        }
        assert_eq!(
            int(get(&evidence, "alpha_operators.divide_by_zero.pending_a")),
            200
        );
        assert_eq!(
            int(get(
                &evidence,
                "alpha_record_bytes.int_type0_assign.type_word"
            )),
            0
        );
        for (key, word, pending) in [
            ("int_type0_assign", "0", 30),
            ("int_type0_add", "256", 230),
            ("float_type2_assign", "2", 30),
        ] {
            let base = format!("alpha_record_bytes.{key}");
            assert_eq!(get(&evidence, &format!("{base}.type_word")), word, "{key}");
            assert_eq!(
                int(get(&evidence, &format!("{base}.pending_a"))),
                pending,
                "{key}"
            );
        }
        assert_eq!(
            int(get(&evidence, "mask_properties.mask_properties.t")),
            128
        );
        assert_eq!(
            int(get(&evidence, "mask_properties.mask_properties.ta")),
            64
        );
        assert_eq!(
            get(&evidence, "mask_properties.mask_properties.tid").trim_matches('"'),
            "M"
        );

        let mut st = state();
        cg(
            &mut st,
            b"A",
            &[
                ("FILE", EngineValue::Str(b"img".to_vec())),
                ("Z", EngineValue::Int(7)),
                ("E", EngineValue::Int(1)),
                ("A", EngineValue::Int(128)),
            ],
        );
        let a = layer_path("A");
        let layer = st.layer(&a).expect("FILE + Z creates the layer");
        assert_eq!(layer.texture, TextureRef::Asset(b"img".to_vec()));
        assert_eq!(layer.z, 7);
        assert_eq!(layer.alpha, 256);
        assert!(layer.pending_visible && layer.pending_visible_dirty);
        assert_eq!(layer.pending_alpha, 128);
        assert!(layer.pending_alpha_dirty);
        assert_eq!(
            st.asset_size(b"img"),
            Some(SizeU32 {
                width: 2,
                height: 2
            })
        );

        for extra in [
            vec![("A", EngineValue::Int(0))],
            vec![("A", EngineValue::Int(0)), ("Z", EngineValue::Int(1))],
            vec![("Z", EngineValue::Int(1))],
        ] {
            let mut st = state();
            cg(&mut st, b"missing", &extra);
            assert!(!st.nodes.contains_key(&layer_path("missing")));
        }

        let mut st = state();
        cg(
            &mut st,
            b"A",
            &[("FILE", EngineValue::Str(b"img".to_vec()))],
        );
        assert!(!st.nodes.contains_key(&layer_path("A")));
        assert!(has_diag(&st, error::code::IMAGE_Z_MISSING));

        let mut st = state();
        cg(
            &mut st,
            b"A",
            &[
                ("FILE", EngineValue::Str(b"img".to_vec())),
                ("Z", EngineValue::Int(1)),
                ("E", EngineValue::Int(1)),
                ("A", EngineValue::Int(128)),
            ],
        );
        cg(
            &mut st,
            b"A",
            &[
                ("FILE", EngineValue::Str(Vec::new())),
                ("Z", EngineValue::Int(1)),
                ("E", EngineValue::Int(1)),
            ],
        );
        let layer = st.layer(&layer_path("A")).expect("empty file layer");
        assert_eq!(layer.fill, Some([128, 128, 128, 0]));
        assert_eq!(
            layer.image_size(),
            Some(SizeU32 {
                width: 1,
                height: 1
            })
        );

        let mut st = state();
        cg(
            &mut st,
            b"A",
            &[
                ("FILE", EngineValue::Str(b"img".to_vec())),
                ("Z", EngineValue::Int(1)),
                ("E", EngineValue::Int(1)),
            ],
        );
        cg(
            &mut st,
            b"A",
            &[("E", EngineValue::Int(0)), ("A", EngineValue::Int(128))],
        );
        let before = st.layer(&layer_path("A")).unwrap().clone();
        cg(
            &mut st,
            b"A",
            &[("FILE", EngineValue::Str(b"other".to_vec()))],
        );
        let after = st.layer(&layer_path("A")).unwrap();
        assert_eq!(after.texture, TextureRef::Asset(b"other".to_vec()));
        assert_eq!(after.pending_visible, before.pending_visible);
        assert_eq!(after.pending_visible_dirty, before.pending_visible_dirty);
        assert_eq!(after.pending_alpha, before.pending_alpha);
        assert_eq!(after.pending_alpha_dirty, before.pending_alpha_dirty);
        assert_eq!(after.pending_visible, false);
        assert_eq!(after.pending_alpha, 128);

        let mut st = state();
        cg(
            &mut st,
            b"A",
            &[
                ("FILE", EngineValue::Str(b"img".to_vec())),
                ("Z", EngineValue::Int(1)),
                ("E", EngineValue::Int(1)),
            ],
        );
        cg(
            &mut st,
            b"B",
            &[
                ("RID", EngineValue::Str(b"A".to_vec())),
                ("Z", EngineValue::Int(2)),
                ("E", EngineValue::Int(1)),
            ],
        );
        assert!(!st.nodes.contains_key(&layer_path("B")));
        assert!(has_diag(&st, error::code::IMAGE_RID_UNSUPPORTED));

        let a_slot = table()
            .params("CG")
            .unwrap()
            .iter()
            .position(|p| p.name == "A")
            .unwrap() as u8;
        for (op, pending) in [(0, 30), (1, 230), (2, 170), (3, 256), (4, 6)] {
            let mut st = state();
            let a = layer_path("A");
            st.create_image(
                &a,
                TextureRef::SolidBlack1x1,
                Some(SizeU32 {
                    width: 4,
                    height: 4,
                }),
            );
            let layer = Arc::make_mut(&mut st.nodes.get_mut(&a).unwrap().layer);
            layer.alpha = 200;
            let mut arg = ArgValue::new(a_slot, Value::Int(if op == 2 { -30 } else { 30 }));
            arg.offset = matches!(op, 1 | 2);
            arg.compound = op;
            st.apply_cg_parts(b"A", None, &[arg], 1, None, None);
            assert_eq!(
                i64::from(st.nodes[&a].layer.pending_alpha),
                pending,
                "operator {op}"
            );
            assert_eq!(st.nodes[&a].layer.alpha, 200);
        }
        let mut st = state();
        let a = layer_path("A");
        st.create_image(
            &a,
            TextureRef::SolidBlack1x1,
            Some(SizeU32 {
                width: 4,
                height: 4,
            }),
        );
        Arc::make_mut(&mut st.nodes.get_mut(&a).unwrap().layer).alpha = 200;
        let mut arg = ArgValue::new(a_slot, Value::Int(0));
        arg.compound = 4;
        st.apply_cg_parts(b"A", None, &[arg], 1, None, None);
        assert_eq!(st.nodes[&a].layer.pending_alpha, 200);

        let mut st = state();
        let a = layer_path("A");
        st.create_image(
            &a,
            TextureRef::SolidBlack1x1,
            Some(SizeU32 {
                width: 4,
                height: 4,
            }),
        );
        Arc::make_mut(&mut st.nodes.get_mut(&a).unwrap().layer).alpha = 200;
        let arg = ArgValue::new(a_slot, Value::Float(30.7));
        st.apply_cg_parts(b"A", None, &[arg], 1, None, None);
        assert_eq!(st.nodes[&a].layer.pending_alpha, 30);

        let mut st = state();
        cg(
            &mut st,
            b"A",
            &[
                ("FILE", EngineValue::Str(b"img".to_vec())),
                ("Z", EngineValue::Int(1)),
                ("T", EngineValue::Int(128)),
                ("TID", EngineValue::Str(b"M".to_vec())),
                ("TA", EngineValue::Int(64)),
            ],
        );
        let t = st
            .nodes
            .get(&layer_path("A"))
            .unwrap()
            .layer
            .transition
            .as_ref()
            .expect("T/TID/TA create a transition");
        assert_eq!((t.t, t.ta), (128, 64));
        assert_eq!(t.tid_raw.as_deref(), Some(b"M".as_slice()));
    }

    fn parse_command(command: &str) -> Vec<(String, Value)> {
        command
            .split_whitespace()
            .map(|token| {
                let (key, value) = token.split_once('=').expect("KEY=value");
                let parsed = if matches!(key, "ID" | "ID2") {
                    Value::Str(value.as_bytes().to_vec())
                } else {
                    let n: i64 = value.parse().expect("integer command value");
                    Value::Int(n)
                };
                (key.to_string(), parsed)
            })
            .collect()
    }

    fn setup_dispatch_state() -> (GfxState, LayerId, LayerId) {
        let mut st = state();
        let a = layer_path("A");
        let b = layer_path("B");
        let key: std::rc::Rc<[u8]> = std::rc::Rc::from(b"A".as_slice());
        let mut rgba = Vec::with_capacity(4 * 4 * 4);
        for i in 0..16u8 {
            rgba.extend_from_slice(&[30 + i, 20 + i, 10 + i, 40 + i]);
        }
        let pixels = std::rc::Rc::new(crate::surface::Texture {
            width: 4,
            height: 4,
            rgba,
        });
        let surface = crate::FrozenSurface::Asset(
            crate::FrozenAsset::from_pixels(key, std::rc::Rc::clone(&pixels))
                .expect("gradient asset"),
        );
        let initial = CopyId(st.next_copy());
        st.frozen_pixels.insert(
            initial,
            FrozenVersion {
                owner: a.clone(),
                surface,
                tinted_glyph: false,
            },
        );
        st.create_image(
            &a,
            TextureRef::Snapshot(initial),
            Some(SizeU32 {
                width: 4,
                height: 4,
            }),
        );
        st.create_image(
            &b,
            TextureRef::SolidBlack1x1,
            Some(SizeU32 {
                width: 4,
                height: 4,
            }),
        );
        Arc::make_mut(&mut st.nodes.get_mut(&b).unwrap().layer).fill = Some([50, 100, 200, 255]);
        (st, a, b)
    }

    fn bgra(mut rgba: Vec<u8>) -> Vec<u8> {
        for px in rgba.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        rgba
    }

    fn expected_case_action(case: &str) -> &'static str {
        match case {
            "akarusa" => "AKARUSA",
            "blur" => "BLUR",
            "blur2" => "BLUR2",
            "blur3" => "BLUR3",
            "blur4" => "BLUR4",
            "diffusion" => "DIFFUSION",
            "horizontal" => "HORIZONTAL",
            "meido" => "MEIDO",
            "mono" => "MONO",
            "mosaic" => "MOSAIC",
            "raster" => "RASTER",
            "raster2" => "RASTER2",
            "raster3" => "RASTER3",
            "reverse" => "REVERSE",
            "saido" => "SAIDO",
            "vertical" => "VERTICAL",
            "sepia" => "SEPIA",
            "whirlpool" => "WHIRLPOOL",
            "rectpaint" => "RECTPAINT",
            "rectpaint2" => "RECTPAINT2",
            "rectpaint3" => "RECTPAINT3",
            "copy2" | "copy2_region" | "copy2_region_4x2" => "COPY2",
            "copy" => "COPY",
            "alloc_4x2" | "alloc_2x4" => "AKARUSA",
            other => panic!("unknown dispatcher case {other}"),
        }
    }

    fn expected_dispatch_op(case: &str) -> i64 {
        match case {
            "akarusa" => 1,
            "blur" => 2,
            "blur2" => 3,
            "blur3" => 4,
            "blur4" => 5,
            "diffusion" => 8,
            "horizontal" => 9,
            "meido" => 10,
            "mono" => 0x11,
            "mosaic" => 0x12,
            "raster" => 0x13,
            "raster2" => 0x14,
            "raster3" => 0x15,
            "reverse" => 0x19,
            "saido" => 0x1b,
            "vertical" => 0x23,
            "sepia" => 0x24,
            "whirlpool" => 0x25,
            "rectpaint" | "rectpaint2" | "rectpaint3" => 0x16,
            "copy2" | "copy2_region" | "copy2_region_4x2" => 7,
            "copy" => 6,
            "alloc_4x2" | "alloc_2x4" => 1,
            other => panic!("unknown dispatcher case {other}"),
        }
    }

    #[test]
    fn p3_dispatcher_vectors_match_0474_dispatcher() {
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/p3_dispatcher_vectors.flat.tsv"
        ));
        let cases: std::collections::BTreeSet<String> = evidence
            .iter()
            .filter_map(|(path, _)| path.split_once('.'))
            .map(|(name, _)| name.to_string())
            .collect();
        assert_eq!(cases.len(), 27);
        let slots: std::collections::BTreeMap<&str, u8> = CGACT_KEYWORDS
            .split(' ')
            .enumerate()
            .map(|(i, s)| (s, i as u8))
            .collect();
        let mut in_place = 0;
        let mut replaced = 0;
        for case in &cases {
            let base = case.as_str();
            assert_eq!(int(get(&evidence, &format!("{base}.ret"))), 0, "{case}");
            assert_eq!(get(&evidence, &format!("{base}.errors")), "[]", "{case}");
            assert_eq!(
                int(get(&evidence, &format!("{base}.dispatch.op"))),
                expected_dispatch_op(case),
                "{case}: dispatcher op"
            );
            let command = get(&evidence, &format!("{base}.command"))
                .trim_matches('"')
                .to_string();
            let args = parse_command(&command);
            let kw = expected_case_action(case);
            assert!(args.iter().any(|(k, _)| k == kw), "{case}: {command}");
            if kw.starts_with("RECTPAINT") {
                let mode = match kw {
                    "RECTPAINT" => 1,
                    "RECTPAINT2" => 2,
                    _ => 3,
                };
                assert_eq!(
                    int(get(&evidence, &format!("{base}.dispatch.mode"))),
                    mode,
                    "{case}: rectpaint mode"
                );
            }
            let flag = int(get(&evidence, &format!("{base}.dispatch.flag")));
            let target = get(&evidence, &format!("{base}.target")).trim_matches('"');
            let source = get(&evidence, &format!("{base}.source")).trim_matches('"');
            if matches!(kw, "COPY" | "COPY2") {
                assert_eq!(flag, 1, "{case}: ID2 present");
                assert_eq!(source, "A");
                assert_eq!(target, "B");
            } else {
                assert_eq!(flag, 0, "{case}: self path");
                assert_eq!(source, "null");
                assert_eq!(target, "A");
            }
            let is_in_place = matches!(kw, "MONO" | "RECTPAINT" | "RECTPAINT2" | "RECTPAINT3");
            if is_in_place {
                in_place += 1;
                assert_eq!(get(&evidence, &format!("{base}.in_place")), "true");
                assert_eq!(get(&evidence, &format!("{base}.allocation_sizes")), "[]");
                assert_eq!(get(&evidence, &format!("{base}.old_buffer_freed")), "false");
                assert_eq!(get(&evidence, &format!("{base}.buffer_replaced")), "false");
                assert_eq!(
                    get(&evidence, &format!("{base}.published_new_buffer")),
                    "false"
                );
                assert_ne!(
                    get(&evidence, &format!("{base}.before.pixels")),
                    get(&evidence, &format!("{base}.after.pixels")),
                    "{case}: in-place write changes pixels"
                );
            } else {
                replaced += 1;
                let sizes = ints(get(&evidence, &format!("{base}.allocation_sizes")));
                assert!(!sizes.is_empty(), "{case}: allocation");
                let w = int(get(&evidence, &format!("{base}.after.w")));
                let h = int(get(&evidence, &format!("{base}.after.h")));
                // (4*h + 4) * w + 4: the non-square cases (alloc_4x2 -> 52, alloc_2x4 -> 44)
                // tell w from h apart
                assert_eq!(sizes[0], 4 * w * h + 4 * w + 4, "{case}: allocation size");
                assert_eq!(get(&evidence, &format!("{base}.in_place")), "false");
                assert_eq!(get(&evidence, &format!("{base}.buffer_replaced")), "true");
                assert_eq!(get(&evidence, &format!("{base}.old_buffer_freed")), "true");
                assert_eq!(
                    get(&evidence, &format!("{base}.published_new_buffer")),
                    "true"
                );
                assert_eq!(
                    get(&evidence, &format!("{base}.after.mask")).trim_matches('"'),
                    if kw == "COPY2" { "B_mask" } else { "A_mask" },
                    "{case}: mask"
                );
                assert_eq!(
                    get(&evidence, &format!("{base}.after.fname")).trim_matches('"'),
                    if kw == "COPY2" { "B_fname" } else { "A_fname" },
                    "{case}: file name"
                );
                if source != "null" {
                    let source_pixels =
                        nested_u8(get(&evidence, &format!("{base}.source_after.pixels")));
                    let target_pixels = nested_u8(get(&evidence, &format!("{base}.after.pixels")));
                    if case.starts_with("copy2_region") {
                        // the region decides the target size: 2x2 and 4x2 here
                        let w = int(get(&evidence, &format!("{base}.after.w")));
                        let h = int(get(&evidence, &format!("{base}.after.h")));
                        assert_eq!(target_pixels.len(), (w * h * 4) as usize);
                        assert_eq!(source_pixels.len(), 64);
                        assert_eq!(int(get(&evidence, &format!("{base}.source_after.w"))), 4);
                    } else {
                        assert_eq!(target_pixels, source_pixels, "{case}: source retained");
                    }
                    assert_eq!(
                        int(get(&evidence, &format!("{base}.source_after.w"))),
                        4,
                        "{case}"
                    );
                    assert_eq!(
                        int(get(&evidence, &format!("{base}.after.h"))),
                        if case.starts_with("copy2_region") {
                            2
                        } else {
                            4
                        },
                        "{case}"
                    );
                }
            }

            let (mut st, a, b) = setup_dispatch_state();
            let call_args: Vec<ArgValue> = args
                .iter()
                .map(|(key, value)| {
                    let slot = *slots.get(key.as_str()).expect("CGACT keyword");
                    ArgValue::new(slot, value.clone())
                })
                .collect();
            st.consume_events(&[VmEvent::DomainCall {
                frame: 1,
                domain: Domain::Graphics,
                name: "CGACT".into(),
                args: call_args,
                script: None,
                pc: None,
            }]);
            let target = if matches!(kw, "COPY" | "COPY2") {
                &b
            } else {
                &a
            };
            if matches!(kw, "COPY" | "COPY2") {
                let actual = st
                    .layer_surface(&b)
                    .unwrap_or_else(|| panic!("{case}: missing COPY target surface"))
                    .to_texture();
                assert_eq!(
                    (actual.width, actual.height),
                    (
                        int(get(&evidence, &format!("{case}.after.w"))) as u32,
                        int(get(&evidence, &format!("{case}.after.h"))) as u32
                    ),
                    "{case}: COPY target size"
                );
                assert_eq!(
                    bgra(actual.rgba),
                    nested_u8(get(&evidence, &format!("{case}.after.pixels"))),
                    "{case}: COPY target pixels"
                );
                let source = st
                    .layer_surface(&a)
                    .expect("COPY source surface")
                    .to_texture();
                assert_eq!(
                    bgra(source.rgba),
                    nested_u8(get(&evidence, &format!("{case}.source_after.pixels"))),
                    "{case}: COPY source preserved"
                );
                assert_eq!(
                    (source.width, source.height),
                    (
                        int(get(&evidence, &format!("{case}.source_after.w"))) as u32,
                        int(get(&evidence, &format!("{case}.source_after.h"))) as u32
                    ),
                    "{case}: COPY source size"
                );
            } else if let Some(op) = st.image_log.last().filter(|op| {
                op.action.name() == kw.to_ascii_lowercase()
                    && op.source == a
                    && op.target.as_ref() == Some(&a)
            }) {
                let _ = op;
            } else {
                let actual = st
                    .layer_surface(&a)
                    .unwrap_or_else(|| panic!("{case}: missing target surface"))
                    .to_texture();
                let expected_w = int(get(&evidence, &format!("{case}.after.w"))) as u32;
                let expected_h = int(get(&evidence, &format!("{case}.after.h"))) as u32;
                assert_eq!(
                    (actual.width, actual.height),
                    (expected_w, expected_h),
                    "{case}: target size"
                );
                let expected = nested_u8(get(&evidence, &format!("{case}.after.pixels")));
                assert_eq!(bgra(actual.rgba), expected, "{case}: target pixels ({kw})");
            }
        }
        assert_eq!(in_place, 4);
        assert_eq!(replaced, 23);
    }

    #[test]
    fn p3_dispatcher_vectors_are_identical_on_the_game_build() {
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/p3_dispatcher_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/p3_dispatcher_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/p3_dispatcher_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "27");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        assert_eq!(
            get(&diff, "twins.dispatcher"),
            get(&check, "code.dispatcher.generated")
        );
        assert_eq!(
            get(&diff, "twins.rectpaint"),
            get(&check, "code.rectpaint.generated")
        );
    }

    #[test]
    fn p3_cg_vectors_are_identical_on_the_game_build() {
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/p3_cg_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/p3_cg_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/p3_cg_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "6");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        assert_eq!(
            get(&diff, "twins.cg"),
            get(&check, "compositor_code.CG_HANDLER.generated")
        );
        assert_eq!(
            get(&diff, "twins.lookup"),
            get(&check, "code.lookup.generated")
        );
    }
}
