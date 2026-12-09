//! Minimal ZIP writer. EPUB needs exact control over the first entry
//! (`mimetype`: stored, no extra field), and the output must be reproducible.

use std::io::Write;

struct Entry {
    name: String,
    crc: u32,
    comp: u32,
    size: u32,
    offset: u32,
    method: u16,
}

#[derive(Default)]
pub struct ZipWriter {
    buf: Vec<u8>,
    entries: Vec<Entry>,
}

// 1980-01-01 00:00:00, the earliest DOS timestamp: keeps output deterministic.
const DOS_TIME: u16 = 0;
const DOS_DATE: u16 = 0x0021;
// Bit 11: file names are UTF-8.
const FLAGS: u16 = 0x0800;

impl ZipWriter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, name: &str, data: &[u8], compress: bool) {
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let (method, body): (u16, Vec<u8>) = if compress && !data.is_empty() {
            let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::new(6));
            e.write_all(data).expect("writing to memory");
            (8, e.finish().expect("writing to memory"))
        } else {
            (0, data.to_vec())
        };
        let offset = self.buf.len() as u32;
        let b = &mut self.buf;
        b.extend_from_slice(&0x04034b50u32.to_le_bytes());
        b.extend_from_slice(&(if method == 8 { 20u16 } else { 10u16 }).to_le_bytes());
        b.extend_from_slice(&FLAGS.to_le_bytes());
        b.extend_from_slice(&method.to_le_bytes());
        b.extend_from_slice(&DOS_TIME.to_le_bytes());
        b.extend_from_slice(&DOS_DATE.to_le_bytes());
        b.extend_from_slice(&crc.sum().to_le_bytes());
        b.extend_from_slice(&(body.len() as u32).to_le_bytes());
        b.extend_from_slice(&(data.len() as u32).to_le_bytes());
        b.extend_from_slice(&(name.len() as u16).to_le_bytes());
        b.extend_from_slice(&0u16.to_le_bytes());
        b.extend_from_slice(name.as_bytes());
        b.extend_from_slice(&body);
        self.entries.push(Entry {
            name: name.to_string(),
            crc: crc.sum(),
            comp: body.len() as u32,
            size: data.len() as u32,
            offset,
            method,
        });
    }

    pub fn finish(mut self) -> Vec<u8> {
        let cd_offset = self.buf.len() as u32;
        for e in &self.entries {
            let b = &mut self.buf;
            b.extend_from_slice(&0x02014b50u32.to_le_bytes());
            b.extend_from_slice(&20u16.to_le_bytes());
            b.extend_from_slice(&(if e.method == 8 { 20u16 } else { 10u16 }).to_le_bytes());
            b.extend_from_slice(&FLAGS.to_le_bytes());
            b.extend_from_slice(&e.method.to_le_bytes());
            b.extend_from_slice(&DOS_TIME.to_le_bytes());
            b.extend_from_slice(&DOS_DATE.to_le_bytes());
            b.extend_from_slice(&e.crc.to_le_bytes());
            b.extend_from_slice(&e.comp.to_le_bytes());
            b.extend_from_slice(&e.size.to_le_bytes());
            b.extend_from_slice(&(e.name.len() as u16).to_le_bytes());
            // extra length, comment length, disk number, internal and external attributes
            b.extend_from_slice(&[0u8; 12]);
            b.extend_from_slice(&e.offset.to_le_bytes());
            b.extend_from_slice(e.name.as_bytes());
        }
        let cd_size = self.buf.len() as u32 - cd_offset;
        let n = self.entries.len() as u16;
        let b = &mut self.buf;
        b.extend_from_slice(&0x06054b50u32.to_le_bytes());
        b.extend_from_slice(&[0u8; 4]);
        b.extend_from_slice(&n.to_le_bytes());
        b.extend_from_slice(&n.to_le_bytes());
        b.extend_from_slice(&cd_size.to_le_bytes());
        b.extend_from_slice(&cd_offset.to_le_bytes());
        b.extend_from_slice(&0u16.to_le_bytes());
        self.buf
    }
}
