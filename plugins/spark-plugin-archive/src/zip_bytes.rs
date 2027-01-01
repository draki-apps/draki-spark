//! Random-access reads over a ZIP byte source.

pub(crate) trait ByteSource {
    fn len(&self) -> u64;
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), String>;
}

impl ByteSource for [u8] {
    fn len(&self) -> u64 {
        self.len() as u64
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), String> {
        let start = usize::try_from(offset).map_err(|_| malformed())?;
        let end = start.checked_add(buf.len()).ok_or_else(malformed)?;
        let slice = self.get(start..end).ok_or_else(malformed)?;
        buf.copy_from_slice(slice);
        Ok(())
    }
}

pub(crate) fn find_eocd_offset(tail: &[u8]) -> Result<usize, String> {
    if tail.len() < 22 {
        return Err(malformed());
    }
    let mut index = tail.len() - 22;
    loop {
        if tail[index] == 0x50
            && tail[index + 1] == 0x4b
            && tail[index + 2] == 0x05
            && tail[index + 3] == 0x06
        {
            let comment_len = usize::from(u16::from_le_bytes([tail[index + 20], tail[index + 21]]));
            if index.checked_add(22 + comment_len) == Some(tail.len()) {
                return Ok(index);
            }
        }
        if index == 0 {
            break;
        }
        index -= 1;
    }
    Err(malformed())
}

pub(crate) fn read_u16(buffer: &[u8], offset: usize) -> Result<u16, String> {
    let bytes = buffer.get(offset..offset + 2).ok_or_else(malformed)?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

pub(crate) fn read_u32(buffer: &[u8], offset: usize) -> Result<u32, String> {
    let bytes = buffer.get(offset..offset + 4).ok_or_else(malformed)?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

pub(crate) fn read_u64(buffer: &[u8], offset: usize) -> Result<u64, String> {
    let bytes = buffer.get(offset..offset + 8).ok_or_else(malformed)?;
    let mut array = [0u8; 8];
    array.copy_from_slice(bytes);
    Ok(u64::from_le_bytes(array))
}

pub(crate) fn malformed() -> String {
    "Refused to extract archive: malformed ZIP header".to_owned()
}

pub(crate) fn corrupt_offsets() -> String {
    "Refused to extract archive: overlapping or corrupt local header offsets".to_owned()
}

impl ByteSource for Vec<u8> {
    fn len(&self) -> u64 {
        self.len() as u64
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), String> {
        self.as_slice().read_at(offset, buf)
    }
}
