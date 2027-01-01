//! Locate a ZIP central directory, including ZIP64.

use super::zip_bytes::{ByteSource, find_eocd_offset, malformed, read_u16, read_u32, read_u64};

const EOCD_SIGNATURE: u32 = 0x0605_4b50;
const ZIP64_EOCD_SIGNATURE: u32 = 0x0606_4b50;
const ZIP64_LOCATOR_SIGNATURE: u32 = 0x0706_4b50;

pub(crate) struct CentralDirectoryLoc {
    pub(crate) entry_count: u64,
    pub(crate) cd_offset: u64,
    pub(crate) cd_size: u64,
    pub(crate) eocd_offset: u64,
}

pub(crate) struct ClassicEocd {
    disk_number: u16,
    cd_disk: u16,
    entries_on_disk: u16,
    total_entries: u16,
    pub(crate) cd_size: u32,
    pub(crate) cd_offset: u32,
}

pub(crate) fn locate_central_directory(
    source: &dyn ByteSource,
    file_len: u64,
) -> Result<CentralDirectoryLoc, String> {
    if file_len < 22 {
        return Err(malformed());
    }
    let tail_len = (u64::from(u16::MAX) + 22).min(file_len);
    let tail_start = file_len - tail_len;
    let mut tail = vec![0u8; usize::try_from(tail_len).map_err(|_| malformed())?];
    source.read_at(tail_start, &mut tail)?;
    let eocd_rel = find_eocd_offset(&tail)?;
    let eocd_offset = tail_start + u64::try_from(eocd_rel).map_err(|_| malformed())?;
    let classic = parse_classic_eocd(&tail[eocd_rel..])?;
    if classic_needs_zip64(&classic) {
        return parse_zip64_directory(source, file_len, eocd_offset);
    }
    if classic.disk_number != 0
        || classic.cd_disk != 0
        || classic.entries_on_disk != classic.total_entries
    {
        return Err(malformed());
    }
    Ok(CentralDirectoryLoc {
        entry_count: u64::from(classic.total_entries),
        cd_offset: u64::from(classic.cd_offset),
        cd_size: u64::from(classic.cd_size),
        eocd_offset,
    })
}

fn classic_needs_zip64(eocd: &ClassicEocd) -> bool {
    eocd.disk_number == u16::MAX
        || eocd.cd_disk == u16::MAX
        || eocd.entries_on_disk == u16::MAX
        || eocd.total_entries == u16::MAX
        || eocd.cd_size == u32::MAX
        || eocd.cd_offset == u32::MAX
}

fn parse_classic_eocd(eocd: &[u8]) -> Result<ClassicEocd, String> {
    if read_u32(eocd, 0)? != EOCD_SIGNATURE {
        return Err(malformed());
    }
    Ok(ClassicEocd {
        disk_number: read_u16(eocd, 4)?,
        cd_disk: read_u16(eocd, 6)?,
        entries_on_disk: read_u16(eocd, 8)?,
        total_entries: read_u16(eocd, 10)?,
        cd_size: read_u32(eocd, 12)?,
        cd_offset: read_u32(eocd, 16)?,
    })
}

fn parse_zip64_directory(
    source: &dyn ByteSource,
    file_len: u64,
    eocd_offset: u64,
) -> Result<CentralDirectoryLoc, String> {
    if eocd_offset < 20 {
        return Err(malformed());
    }
    let mut locator = [0u8; 20];
    source.read_at(eocd_offset - 20, &mut locator)?;
    if read_u32(&locator, 0)? != ZIP64_LOCATOR_SIGNATURE {
        return Err(malformed());
    }
    let zip64_offset = read_u64(&locator, 8)?;
    let mut header = [0u8; 56];
    source.read_at(zip64_offset, &mut header)?;
    if read_u32(&header, 0)? != ZIP64_EOCD_SIGNATURE || read_u64(&header, 4)? < 44 {
        return Err(malformed());
    }
    let record_end = zip64_offset
        .checked_add(12)
        .and_then(|value| value.checked_add(read_u64(&header, 4).ok()?))
        .ok_or_else(malformed)?;
    if record_end > file_len || read_u32(&header, 16)? != 0 || read_u32(&header, 20)? != 0 {
        return Err(malformed());
    }
    let entries_on_disk = read_u64(&header, 24)?;
    let total_entries = read_u64(&header, 32)?;
    if entries_on_disk != total_entries {
        return Err(malformed());
    }
    Ok(CentralDirectoryLoc {
        entry_count: total_entries,
        cd_offset: read_u64(&header, 48)?,
        cd_size: read_u64(&header, 40)?,
        eocd_offset,
    })
}

pub(crate) fn read_central_directory(
    source: &dyn ByteSource,
    file_len: u64,
    location: &CentralDirectoryLoc,
) -> Result<Vec<u8>, String> {
    let cd_end = location
        .cd_offset
        .checked_add(location.cd_size)
        .ok_or_else(malformed)?;
    if cd_end > file_len {
        return Err(malformed());
    }
    let eocd_fixed_end = location.eocd_offset.checked_add(22).ok_or_else(malformed)?;
    if location.cd_offset < eocd_fixed_end && cd_end > location.eocd_offset {
        return Err(malformed());
    }
    let len = usize::try_from(location.cd_size).map_err(|_| malformed())?;
    let mut buffer = vec![0u8; len];
    if !buffer.is_empty() {
        source.read_at(location.cd_offset, &mut buffer)?;
    }
    Ok(buffer)
}
