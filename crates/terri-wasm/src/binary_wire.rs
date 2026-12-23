//! Shared little-endian binary writer for browser UI view payloads.

pub(crate) struct WireWriter(Vec<u8>);

impl WireWriter {
    pub(crate) fn with_version(version: u8) -> Self {
        Self(vec![version])
    }

    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.0
    }

    pub(crate) fn u8(&mut self, value: u8) {
        self.0.push(value);
    }

    pub(crate) fn bool(&mut self, value: bool) {
        self.0.push(u8::from(value));
    }

    pub(crate) fn u16(&mut self, value: u16) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    pub(crate) fn u32(&mut self, value: u32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    pub(crate) fn i32(&mut self, value: i32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    pub(crate) fn i64(&mut self, value: i64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    pub(crate) fn u64(&mut self, value: u64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    pub(crate) fn f32(&mut self, value: f32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    pub(crate) fn str(&mut self, value: &str) {
        let len = u32::try_from(value.len()).expect("wire string length exceeds u32::MAX");
        self.u32(len);
        self.0.extend_from_slice(value.as_bytes());
    }

    pub(crate) fn opt_u32(&mut self, value: Option<u32>) {
        match value {
            Some(v) => {
                self.bool(true);
                self.u32(v);
            }
            None => self.bool(false),
        }
    }

    pub(crate) fn opt_u64(&mut self, value: Option<u64>) {
        match value {
            Some(v) => {
                self.bool(true);
                self.u64(v);
            }
            None => self.bool(false),
        }
    }

    pub(crate) fn opt_i64(&mut self, value: Option<i64>) {
        match value {
            Some(v) => {
                self.bool(true);
                self.i64(v);
            }
            None => self.bool(false),
        }
    }

    pub(crate) fn opt_str(&mut self, value: Option<&str>) {
        match value {
            Some(s) => {
                self.bool(true);
                self.str(s);
            }
            None => self.bool(false),
        }
    }
}
