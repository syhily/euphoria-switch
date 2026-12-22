use yu_model::value::VarRef;
use yu_model::value::VarSpace;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WireError;

impl core::fmt::Display for WireError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("wire format error")
    }
}

impl std::error::Error for WireError {}

pub(super) trait Wire: Sized {
    fn put(&self, out: &mut Vec<u8>) -> Result<(), WireError>;
    fn get(input: &mut &[u8]) -> Option<Self>;
}

macro_rules! integer {
    ($($ty:ty),*) => {$(
        impl Wire for $ty {
            fn put(&self, out: &mut Vec<u8>) -> Result<(), WireError> {
                out.extend_from_slice(&self.to_le_bytes());
                Ok(())
            }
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
    fn put(&self, out: &mut Vec<u8>) -> Result<(), WireError> {
        (*self as u8).put(out)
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
    fn put(&self, out: &mut Vec<u8>) -> Result<(), WireError> {
        self.is_some().put(out)?;
        if let Some(v) = self {
            v.put(out)?;
        }
        Ok(())
    }
    fn get(input: &mut &[u8]) -> Option<Self> {
        Some(if bool::get(input)? { Some(T::get(input)?) } else { None })
    }
}
impl<T: Wire> Wire for Vec<T> {
    fn put(&self, out: &mut Vec<u8>) -> Result<(), WireError> {
        u32::try_from(self.len()).map_err(|_| WireError)?.put(out)?;
        for v in self {
            v.put(out)?;
        }
        Ok(())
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
    fn put(&self, out: &mut Vec<u8>) -> Result<(), WireError> {
        for value in self {
            value.put(out)?;
        }
        Ok(())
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
    fn put(&self, out: &mut Vec<u8>) -> Result<(), WireError> {
        self.0.put(out)?;
        self.1.put(out)?;
        Ok(())
    }
    fn get(input: &mut &[u8]) -> Option<Self> {
        Some((u32::get(input)?, u32::get(input)?))
    }
}
impl Wire for VarRef {
    fn put(&self, out: &mut Vec<u8>) -> Result<(), WireError> {
        self.space.prefix().put(out)?;
        self.id.put(out)?;
        Ok(())
    }
    fn get(input: &mut &[u8]) -> Option<Self> {
        Some(Self::new(VarSpace::from_prefix(u8::get(input)?), u16::get(input)?))
    }
}

macro_rules! record {
    ($ty:ident {$($field:ident),+}) => {
        impl crate::vm::plan::wire::Wire for $ty {
            fn put(&self, out: &mut Vec<u8>) -> Result<(), crate::vm::plan::wire::WireError> {
                $(crate::vm::plan::wire::Wire::put(&self.$field, out)?;)+
                Ok(())
            }
            fn get(input: &mut &[u8]) -> Option<Self> {
                Some(Self { $($field: crate::vm::plan::wire::Wire::get(input)?),+ })
            }
        }
    };
}

macro_rules! variants {
    ($ty:ident { $($tag:literal => $name:ident $(($($arg:ident),+))? $({$($field:ident),+})?),+ $(,)? }) => {
        impl crate::vm::plan::wire::Wire for $ty {
            fn put(&self, out: &mut Vec<u8>) -> Result<(), crate::vm::plan::wire::WireError> {
                match self {
                    $(Self::$name $(($($arg),+))? $({$($field),+})? => {
                        out.push($tag);
                        $($($arg.put(out)?;)+)?
                        $($($field.put(out)?;)+)?
                    },)+
                }
                Ok(())
            }
            fn get(input: &mut &[u8]) -> Option<Self> {
                Some(match u8::get(input)? {
                    $($tag => Self::$name $(($(variants!(@read $arg input)),+))? $({$($field: crate::vm::plan::wire::Wire::get(input)?),+})?,)+
                    _ => return None,
                })
            }
        }
    };
    (@read $arg:ident $input:ident) => {crate::vm::plan::wire::Wire::get($input)?};
}

pub(super) use record;
pub(super) use variants;
