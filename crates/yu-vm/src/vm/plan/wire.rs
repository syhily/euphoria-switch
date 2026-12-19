use yu_model::value::VarRef;
use yu_model::value::VarSpace;

pub(super) trait Wire: Sized {
    fn put(&self, out: &mut Vec<u8>);
    fn get(input: &mut &[u8]) -> Option<Self>;
}

macro_rules! integer {
    ($($ty:ty),*) => {$(
        impl Wire for $ty {
            fn put(&self, out: &mut Vec<u8>) { out.extend_from_slice(&self.to_le_bytes()); }
            fn get(input: &mut &[u8]) -> Option<Self> {
                let (head, rest) = input.split_at_checked(size_of::<Self>())?;
                *input = rest;
                Some(Self::from_le_bytes(head.try_into().ok()?))
            }
        }
    )*};
}
integer!(u8, u16, u32, i32, i64);

impl Wire for bool {
    fn put(&self, out: &mut Vec<u8>) {
        (*self as u8).put(out);
    }
    fn get(input: &mut &[u8]) -> Option<Self> {
        match u8::get(input)? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
}
impl<T: Wire> Wire for Option<T> {
    fn put(&self, out: &mut Vec<u8>) {
        self.is_some().put(out);
        if let Some(v) = self {
            v.put(out);
        }
    }
    fn get(input: &mut &[u8]) -> Option<Self> {
        Some(if bool::get(input)? { Some(T::get(input)?) } else { None })
    }
}
impl<T: Wire> Wire for Vec<T> {
    fn put(&self, out: &mut Vec<u8>) {
        u32::try_from(self.len()).expect("AOT vector too long").put(out);
        for v in self {
            v.put(out);
        }
    }
    fn get(input: &mut &[u8]) -> Option<Self> {
        let count = u32::get(input)? as usize;
        if count > input.len() {
            return None;
        }
        (0..count).map(|_| T::get(input)).collect()
    }
}
impl<T: Wire, const N: usize> Wire for [T; N] {
    fn put(&self, out: &mut Vec<u8>) {
        for value in self {
            value.put(out);
        }
    }

    fn get(input: &mut &[u8]) -> Option<Self> {
        let mut values = Vec::with_capacity(N);
        for _ in 0..N {
            values.push(T::get(input)?);
        }
        values.try_into().ok()
    }
}

impl Wire for (u32, u32) {
    fn put(&self, out: &mut Vec<u8>) {
        self.0.put(out);
        self.1.put(out);
    }
    fn get(input: &mut &[u8]) -> Option<Self> {
        Some((u32::get(input)?, u32::get(input)?))
    }
}
impl Wire for VarRef {
    fn put(&self, out: &mut Vec<u8>) {
        self.space.prefix().put(out);
        self.id.put(out);
    }
    fn get(input: &mut &[u8]) -> Option<Self> {
        Some(Self::new(VarSpace::from_prefix(u8::get(input)?), u16::get(input)?))
    }
}

macro_rules! record {
    ($ty:ident {$($field:ident),+}) => {
        impl Wire for $ty {
            fn put(&self,out:&mut Vec<u8>) {$(self.$field.put(out);)+}
            fn get(input:&mut &[u8])->Option<Self>{Some(Self{$($field:Wire::get(input)?),+})}
        }
    };
}
macro_rules! variants_impl {
    ($ty:ident { $($tag:literal => $name:ident $(($($arg:ident),+))? $({$($field:ident),+})?),+ $(,)? } ; $($other:tt)*) => {
        impl Wire for $ty {
            fn put(&self, out:&mut Vec<u8>) {
                match self {
                    $(Self::$name $(($($arg),+))? $({$($field),+})? => {
                        out.push($tag);
                        $($($arg.put(out);)+)?
                        $($($field.put(out);)+)?
                    },)+
                    $($other)*
                }
            }
            fn get(input:&mut &[u8])->Option<Self> {
                Some(match u8::get(input)? {
                    $($tag => Self::$name $(($(variants_impl!(@read $arg input)),+))? $({$($field:Wire::get(input)?),+})?,)+
                    _=>return None,
                })
            }
        }
    };
    (@read $arg:ident $input:ident) => {Wire::get($input)?};
}

macro_rules! variants {
    ($ty:ident { $($tag:literal => $name:ident $(($($arg:ident),+))? $({$($field:ident),+})?),+ $(,)? }) => {
        variants_impl!($ty { $($tag => $name $(($($arg),+))? $({$($field),+})?),+ };);
    };
}

pub(super) use record;
pub(super) use variants;
pub(super) use variants_impl;
