#![forbid(unsafe_code)]

use std::fmt;

pub mod campaign;
pub mod combat;
pub mod game_data;
#[cfg(any(target_arch = "wasm32", test))]
mod game_wasm;
pub mod math;
#[cfg(target_arch = "wasm32")]
mod renderer;
pub mod scene;
pub mod ue3;
#[cfg(any(target_arch = "wasm32", test))]
mod wasm;
pub mod zip;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl Error {
    pub fn new(msg: impl Into<String>) -> Self {
        Self(msg.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

pub struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    pub fn pos(&self) -> usize {
        self.pos
    }

    pub fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    pub fn seek(&mut self, pos: usize) -> Result<(), Error> {
        if pos > self.data.len() {
            return Err(Error::new(format!(
                "seek {pos} out of bounds (len {})",
                self.data.len()
            )));
        }
        self.pos = pos;
        Ok(())
    }

    pub fn skip(&mut self, n: usize) -> Result<(), Error> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or_else(|| Error::new("reader offset overflow"))?;
        self.seek(end)
    }

    pub fn read_bytes(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let start = self.pos;
        self.skip(n)?;
        Ok(&self.data[start..self.pos])
    }

    pub fn read_u8(&mut self) -> Result<u8, Error> {
        Ok(self.read_bytes(1)?[0])
    }

    pub fn read_i8(&mut self) -> Result<i8, Error> {
        Ok(self.read_u8()? as i8)
    }

    pub fn read_u16(&mut self) -> Result<u16, Error> {
        Ok(u16::from_le_bytes(self.read_bytes(2)?.try_into().unwrap()))
    }

    pub fn read_i16(&mut self) -> Result<i16, Error> {
        Ok(i16::from_le_bytes(self.read_bytes(2)?.try_into().unwrap()))
    }

    pub fn read_u32(&mut self) -> Result<u32, Error> {
        Ok(u32::from_le_bytes(self.read_bytes(4)?.try_into().unwrap()))
    }

    pub fn read_u64(&mut self) -> Result<u64, Error> {
        Ok(u64::from_le_bytes(self.read_bytes(8)?.try_into().unwrap()))
    }

    pub fn read_i32(&mut self) -> Result<i32, Error> {
        Ok(i32::from_le_bytes(self.read_bytes(4)?.try_into().unwrap()))
    }

    pub fn read_f32(&mut self) -> Result<f32, Error> {
        Ok(f32::from_le_bytes(self.read_bytes(4)?.try_into().unwrap()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reader_reads_le_and_tracks_position() {
        let buf = [
            0x34, 0x12, 0x78, 0x56, 0x34, 0x12, 0xfe, 0xff, 0xff, 0xff, 0x01, 0x02, 0x03, 0x04,
            0x05, 0x06, 0x07, 0x08,
        ];
        let mut r = Reader::new(&buf);
        assert_eq!(r.pos(), 0);
        assert_eq!(r.remaining(), buf.len());
        assert_eq!(r.read_u16().unwrap(), 0x1234);
        assert_eq!(r.read_u32().unwrap(), 0x1234_5678);
        assert_eq!(r.read_i32().unwrap(), -2);
        assert_eq!(r.read_u64().unwrap(), 0x0807_0605_0403_0201);
        assert_eq!(r.remaining(), 0);
        assert_eq!(r.pos(), buf.len());
        assert!(r.seek(2).is_ok());
        assert_eq!(r.read_bytes(2).unwrap(), &[0x78, 0x56]);
        assert!(r.skip(2).is_ok());
        assert_eq!(r.pos(), 6);
        assert!(r.seek(buf.len()).is_ok());
    }

    #[test]
    fn reader_rejects_eof_and_overflow() {
        let mut r = Reader::new(&[1, 2, 3]);
        assert!(r.read_u32().is_err());
        assert_eq!(r.pos(), 0);
        assert!(r.seek(4).is_err());
        assert!(r.skip(4).is_err());
        assert!(r.skip(usize::MAX).is_err());
        r.seek(1).unwrap();
        assert!(r.skip(usize::MAX).is_err());
    }
}
