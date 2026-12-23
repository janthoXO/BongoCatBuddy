//! Reads the object table of the game's Unity files: serialized files of format 22 without type
//! trees, so whoever wants an object's fields has to know their order.

use std::io;

pub struct Object<'a> {
    pub id: i64,
    pub class: i32,
    pub data: &'a [u8],
}

pub fn objects(f: &[u8]) -> io::Result<Vec<Object<'_>>> {
    if u32::from_be_bytes(get(f, 8)?) != 22 {
        return Err(bad("unsupported unity file version"));
    }
    if f.get(16) != Some(&0) {
        return Err(bad("big-endian unity file"));
    }
    let data_offset = u64::from_be_bytes(get(f, 32)?) as usize;

    let mut r = Reader { f, pos: 48 };
    while r.u8()? != 0 {} // unity version string
    r.skip(4)?; // target platform
    if r.u8()? != 0 {
        return Err(bad("type trees present, layout unknown"));
    }
    let mut classes = Vec::new();
    for _ in 0..r.i32()? {
        let class = r.i32()?;
        r.skip(1 + 2)?; // stripped flag, script type index
        r.skip(if class == 114 { 32 } else { 16 })?; // (script id +) type hash
        classes.push(class);
    }
    let mut out = Vec::new();
    for _ in 0..r.i32()? {
        r.pos = r.pos.next_multiple_of(4);
        let id = r.i64()?;
        let start = data_offset.saturating_add(r.i64()? as usize);
        let len = r.u32()? as usize;
        let class = *classes.get(r.i32()? as usize).ok_or_else(|| bad("unknown object type"))?;
        let data = f.get(start..start.saturating_add(len)).ok_or_else(|| bad("object out of range"))?;
        out.push(Object { id, class, data });
    }
    Ok(out)
}

pub struct Reader<'a> {
    pub f: &'a [u8],
    pub pos: usize,
}

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let v = get(self.f, self.pos)?;
        self.pos += N;
        Ok(v)
    }
    pub fn skip(&mut self, n: usize) -> io::Result<()> {
        self.pos += n;
        (self.pos <= self.f.len()).then_some(()).ok_or_else(|| bad("unexpected end of file"))
    }
    /// Length, text, padding to 4.
    pub fn string(&mut self) -> io::Result<String> {
        let len = self.u32()? as usize;
        let s = self.f.get(self.pos..self.pos + len).ok_or_else(|| bad("unexpected end of file"))?;
        let s = std::str::from_utf8(s).map_err(|_| bad("not a string"))?.to_string();
        self.pos = (self.pos + len).next_multiple_of(4);
        Ok(s)
    }
    /// A reference to another object: its file (0 = this one) and id.
    pub fn link(&mut self) -> io::Result<(i32, i64)> {
        Ok((self.i32()?, self.i64()?))
    }
    fn u8(&mut self) -> io::Result<u8> {
        Ok(self.take::<1>()?[0])
    }
    pub fn i32(&mut self) -> io::Result<i32> {
        Ok(i32::from_le_bytes(self.take()?))
    }
    pub fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.take()?))
    }
    pub fn i64(&mut self) -> io::Result<i64> {
        Ok(i64::from_le_bytes(self.take()?))
    }
}

pub fn get<const N: usize>(f: &[u8], o: usize) -> io::Result<[u8; N]> {
    f.get(o..o + N)
        .map(|s| s.try_into().unwrap())
        .ok_or_else(|| bad("unexpected end of file"))
}

pub fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}
