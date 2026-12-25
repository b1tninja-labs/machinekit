//! Shared decoding steps.

use machinekit_core::{Cursor, Error, Limits, Result};

/// A cursor over `bytes`, after the input limit.
pub(crate) fn open<'a>(bytes: &'a [u8], limits: &Limits) -> Result<Cursor<'a>> {
    let len = bytes.len() as u64;
    if len > limits.max_input {
        return Err(Error::Limit {
            limit: "max_input",
            value: len,
            max: limits.max_input,
        });
    }
    Ok(Cursor::new(bytes, 0))
}

/// Refuses bytes after the structure.
pub(crate) fn end(c: &Cursor<'_>, field: &'static str) -> Result<()> {
    if c.remaining() != 0 {
        return Err(Error::Invalid {
            field,
            offset: c.offset(),
            reason: "longer than the structure",
        });
    }
    Ok(())
}

pub(crate) fn within_count(value: u64, limits: &Limits) -> Result<()> {
    if value > limits.max_count {
        return Err(Error::Limit {
            limit: "max_count",
            value,
            max: limits.max_count,
        });
    }
    Ok(())
}

pub(crate) fn u64s<const N: usize>(c: &mut Cursor<'_>, field: &'static str) -> Result<[u64; N]> {
    let mut out = [0; N];
    for v in &mut out {
        *v = c.u64(field)?;
    }
    Ok(out)
}
