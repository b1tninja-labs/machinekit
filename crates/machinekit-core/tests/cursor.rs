//! The byte cursor through the public API.

use machinekit_core::{Cursor, Error};

#[test]
fn never_panics_and_names_the_field() {
    let bytes = [0x5A; 17];
    for len in 0..=bytes.len() {
        for skip in 0..=len {
            for want in [0, 1, 2, 4, 8, 16, 17, 18, usize::MAX] {
                let mut c = Cursor::new(&bytes[..len], 1000);
                c.take("skip", skip).unwrap();
                match c.take("wanted", want) {
                    Ok(out) => assert_eq!(out.len(), want),
                    Err(error) => assert_eq!(
                        error,
                        Error::Truncated {
                            field: "wanted",
                            offset: 1000 + skip as u64,
                            need: want as u64,
                            have: (len - skip) as u64,
                        }
                    ),
                }
            }
        }
        let empty = &bytes[..0];
        let truncated = |field, need| Error::Truncated {
            field,
            offset: 7,
            need,
            have: 0,
        };
        let c = || Cursor::new(empty, 7);
        assert_eq!(c().u8("a"), Err(truncated("a", 1)));
        assert_eq!(c().u16("b"), Err(truncated("b", 2)));
        assert_eq!(c().u32("c"), Err(truncated("c", 4)));
        assert_eq!(c().u64("d"), Err(truncated("d", 8)));
        assert_eq!(c().array::<3>("e"), Err(truncated("e", 3)));
    }
}
