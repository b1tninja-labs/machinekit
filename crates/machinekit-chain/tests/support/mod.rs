//! Small VHDX files made with `vhdkit`'s writer, then given the header GUIDs a test wants.

#![allow(dead_code)]

use vhdkit::crc32c::checksum;
use vhdkit::disk::{Image, OpenOptions};
use vhdkit::write::{
    ChildIdentity, ChildOptions, CreateOptions, NewIdentity, ParentPaths, create_child, import,
};
use vhdkit::{ByteSource, ByteStore, Error, Guid};

/// An image in memory.
pub struct Mem(pub Vec<u8>);

impl ByteSource for Mem {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), Error> {
        self.0.as_slice().read_at(offset, buf)
    }
}

impl ByteStore for Mem {
    fn write_at(&mut self, offset: u64, buf: &[u8]) -> Result<(), Error> {
        let at = usize::try_from(offset).map_err(|_| Error::Source)?;
        self.0
            .get_mut(at..at + buf.len())
            .ok_or(Error::Source)?
            .copy_from_slice(buf);
        Ok(())
    }

    fn set_len(&mut self, len: u64) -> Result<(), Error> {
        self.0
            .resize(usize::try_from(len).map_err(|_| Error::Source)?, 0);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Error> {
        Ok(())
    }
}

pub fn guid(n: u8) -> Guid {
    Guid::from_bytes([n; 16])
}

/// Sets 16 bytes of both headers and their checksums (2.2.2: `FileWriteGuid` at 16, `DataWriteGuid` at 32).
fn patch_header(image: &mut [u8], at: usize, value: Guid) {
    for start in [64 << 10, 128 << 10] {
        let header = &mut image[start..start + 4096];
        if !header.starts_with(b"head") {
            continue;
        }
        header[at..at + 16].copy_from_slice(value.as_bytes());
        header[4..8].fill(0);
        let crc = checksum(header);
        header[4..8].copy_from_slice(&crc.to_le_bytes());
    }
}

pub fn patch_file_write(image: &mut [u8], value: Guid) {
    patch_header(image, 16, value);
}

pub fn patch_data_write(image: &mut [u8], value: Guid) {
    patch_header(image, 32, value);
}

/// An 8 MiB disk with no parent whose second MiB holds `0xAB`.
pub fn base(data: u8, file: u8) -> Vec<u8> {
    base_with_sectors(data, file, 512)
}

pub fn base_with_sectors(data: u8, file: u8, sector: u32) -> Vec<u8> {
    let mut raw = vec![0u8; 8 << 20];
    raw[1 << 20..2 << 20].fill(0xAB);
    let identity = NewIdentity {
        file_write_guid: guid(file),
        data_write_guid: guid(data),
        virtual_disk_id: guid(0xD1),
    };
    let options = CreateOptions::new()
        .with_block_size(1 << 20)
        .with_logical_sector_size(sector);
    let mut store = Mem(Vec::new());
    import(&mut store, raw.as_slice(), &identity, &options).unwrap();
    store.0
}

/// A differencing file whose `parent_linkage` is `guid(linkage)`. It is made from a copy of `template`, a file with
/// no parent, given that `DataWriteGuid`, so a test can name a parent that does not exist or makes a loop.
pub fn child(template: &[u8], linkage: u8, data: u8, file: u8, relative: &str) -> Vec<u8> {
    let mut parent = template.to_vec();
    patch_data_write(&mut parent, guid(linkage));
    let parent = Image::open(Mem(parent), &OpenOptions::new()).unwrap();
    // The writer wants a fresh `DataWriteGuid`; the one asked for is set afterwards.
    let identity = ChildIdentity {
        file_write_guid: guid(file),
        data_write_guid: guid(0xEE),
    };
    let paths = ParentPaths {
        relative: Some(relative),
        ..ParentPaths::default()
    };
    let mut store = Mem(Vec::new());
    create_child(&mut store, &parent, &identity, &paths, &ChildOptions::new()).unwrap();
    patch_data_write(&mut store.0, guid(data));
    store.0
}
