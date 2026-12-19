use crate::{Error, Reader};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Eocd {
    pub cd_offset: u32,
    pub cd_size: u32,
    pub entry_count: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipEntry {
    pub name: String,
    pub method: u16,
    pub compressed_size: u32,
    pub uncompressed_size: u32,
    pub local_header_offset: u32,
}

pub fn find_eocd(tail: &[u8]) -> Result<Eocd, Error> {
    if tail.len() < 22 {
        return Err(Error::new("EOCD buffer too short"));
    }
    let start = tail.len().saturating_sub(22 + usize::from(u16::MAX));
    for pos in (start..=tail.len() - 22).rev() {
        if &tail[pos..pos + 4] != b"PK\x05\x06" {
            continue;
        }
        let mut r = Reader::new(&tail[pos + 4..]);
        let disk = r.read_u16()?;
        let cd_disk = r.read_u16()?;
        let disk_entries = r.read_u16()?;
        let total_entries = r.read_u16()?;
        let cd_size = r.read_u32()?;
        let cd_offset = r.read_u32()?;
        let comment_len = usize::from(r.read_u16()?);
        if comment_len != r.remaining() {
            continue;
        }
        if disk != 0 || cd_disk != 0 || disk_entries != total_entries {
            return Err(Error::new("multi-disk ZIP archives are not supported"));
        }
        if total_entries == u16::MAX || cd_size == u32::MAX || cd_offset == u32::MAX {
            return Err(Error::new("ZIP64 archives are not supported"));
        }
        return Ok(Eocd {
            cd_offset,
            cd_size,
            entry_count: total_entries,
        });
    }
    Err(Error::new("EOCD signature not found"))
}

pub fn parse_central_dir(cd: &[u8], entry_count: u16) -> Result<Vec<ZipEntry>, Error> {
    let mut entries = Vec::with_capacity(usize::from(entry_count).min(cd.len() / 46));
    let mut r = Reader::new(cd);
    for _ in 0..entry_count {
        if r.read_bytes(4)? != b"PK\x01\x02" {
            return Err(Error::new("invalid central directory signature"));
        }
        r.skip(6)?;
        let method = r.read_u16()?;
        r.skip(8)?;
        let compressed_size = r.read_u32()?;
        let uncompressed_size = r.read_u32()?;
        let name_len = usize::from(r.read_u16()?);
        let extra_len = usize::from(r.read_u16()?);
        let comment_len = usize::from(r.read_u16()?);
        let disk_start = r.read_u16()?;
        if disk_start != 0 {
            return Err(Error::new(
                "multi-disk central directory entry is not supported",
            ));
        }
        r.skip(6)?;
        let local_header_offset = r.read_u32()?;
        if compressed_size == u32::MAX
            || uncompressed_size == u32::MAX
            || local_header_offset == u32::MAX
        {
            return Err(Error::new("ZIP64 central directory entry is not supported"));
        }
        let name = String::from_utf8_lossy(r.read_bytes(name_len)?).into_owned();
        r.skip(extra_len)?;
        r.skip(comment_len)?;
        entries.push(ZipEntry {
            name,
            method,
            compressed_size,
            uncompressed_size,
            local_header_offset,
        });
    }
    Ok(entries)
}

pub fn parse_local_data_offset(lfh: &[u8], local_header_offset: u32) -> Result<u32, Error> {
    if lfh.len() < 30 {
        return Err(Error::new("local file header too short"));
    }
    let mut r = Reader::new(lfh);
    if r.read_bytes(4)? != b"PK\x03\x04" {
        return Err(Error::new("invalid local file header signature"));
    }
    r.skip(4)?;
    let method = r.read_u16()?;
    if method != 0 {
        return Err(Error::new(format!(
            "unsupported compression method {method}"
        )));
    }
    r.skip(16)?;
    let name_len = u32::from(r.read_u16()?);
    let extra_len = u32::from(r.read_u16()?);
    local_header_offset
        .checked_add(30)
        .and_then(|n| n.checked_add(name_len))
        .and_then(|n| n.checked_add(extra_len))
        .ok_or_else(|| Error::new("local data offset overflow"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_eocd(
        disk: u16,
        cd_disk: u16,
        disk_entries: u16,
        total_entries: u16,
        cd_size: u32,
        cd_offset: u32,
        comment: &[u8],
    ) -> Vec<u8> {
        let mut buf = Vec::with_capacity(22 + comment.len());
        buf.extend_from_slice(b"PK\x05\x06");
        buf.extend_from_slice(&disk.to_le_bytes());
        buf.extend_from_slice(&cd_disk.to_le_bytes());
        buf.extend_from_slice(&disk_entries.to_le_bytes());
        buf.extend_from_slice(&total_entries.to_le_bytes());
        buf.extend_from_slice(&cd_size.to_le_bytes());
        buf.extend_from_slice(&cd_offset.to_le_bytes());
        buf.extend_from_slice(&(comment.len() as u16).to_le_bytes());
        buf.extend_from_slice(comment);
        buf
    }

    fn make_cd_entry(
        name: &[u8],
        method: u16,
        compressed_size: u32,
        uncompressed_size: u32,
        local_header_offset: u32,
        extra: &[u8],
        comment: &[u8],
    ) -> Vec<u8> {
        let mut buf = Vec::with_capacity(46 + name.len() + extra.len() + comment.len());
        buf.extend_from_slice(b"PK\x01\x02");
        buf.extend_from_slice(&[0xaa; 6]);
        buf.extend_from_slice(&method.to_le_bytes());
        buf.extend_from_slice(&[0xbb; 8]);
        buf.extend_from_slice(&compressed_size.to_le_bytes());
        buf.extend_from_slice(&uncompressed_size.to_le_bytes());
        buf.extend_from_slice(&(name.len() as u16).to_le_bytes());
        buf.extend_from_slice(&(extra.len() as u16).to_le_bytes());
        buf.extend_from_slice(&(comment.len() as u16).to_le_bytes());
        buf.extend_from_slice(&[0, 0, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc]);
        buf.extend_from_slice(&local_header_offset.to_le_bytes());
        buf.extend_from_slice(name);
        buf.extend_from_slice(extra);
        buf.extend_from_slice(comment);
        buf
    }

    fn make_lfh(method: u16, name_len: u16, extra_len: u16) -> Vec<u8> {
        let mut buf = Vec::with_capacity(30);
        buf.extend_from_slice(b"PK\x03\x04");
        buf.extend_from_slice(&[0xdd; 4]);
        buf.extend_from_slice(&method.to_le_bytes());
        buf.extend_from_slice(&[0xee; 16]);
        buf.extend_from_slice(&name_len.to_le_bytes());
        buf.extend_from_slice(&extra_len.to_le_bytes());
        buf
    }

    #[test]
    fn test_find_eocd_with_comment_and_fake_sig() {
        let mut tail = b"prefixPK\x05\x06bogus-bytes-before-real".to_vec();
        tail.extend_from_slice(&make_eocd(0, 0, 7, 7, 0x1234, 0x5678_9abc, b"hello"));
        assert_eq!(
            find_eocd(&tail).unwrap(),
            Eocd {
                cd_offset: 0x5678_9abc,
                cd_size: 0x1234,
                entry_count: 7,
            }
        );

        // Fake signature inside the comment with mismatched comment_len and disk != 0 is skipped.
        let fake_in_comment =
            b"PK\x05\x06\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x99\x00";
        let tail_with_fake_comment = make_eocd(0, 0, 3, 3, 200, 1000, fake_in_comment);
        assert_eq!(
            find_eocd(&tail_with_fake_comment).unwrap(),
            Eocd {
                cd_offset: 1000,
                cd_size: 200,
                entry_count: 3,
            }
        );

        // Tail longer than 22 + u16::MAX skips signatures beyond the maximum EOCD window.
        let mut oversized = vec![0u8; 70_000];
        oversized[..4].copy_from_slice(b"PK\x05\x06");
        oversized.extend_from_slice(&make_eocd(0, 0, 1, 1, 46, 0, b"ok"));
        assert_eq!(
            find_eocd(&oversized).unwrap(),
            Eocd {
                cd_offset: 0,
                cd_size: 46,
                entry_count: 1,
            }
        );

        // Exact 22-byte EOCD with no comment.
        let minimal = make_eocd(0, 0, 0, 0, 0, 0, b"");
        assert_eq!(
            find_eocd(&minimal).unwrap(),
            Eocd {
                cd_offset: 0,
                cd_size: 0,
                entry_count: 0,
            }
        );
    }

    #[test]
    fn test_parse_central_dir_multiple() {
        let mut cd = make_cd_entry(b"assets/Core.xxx", 0, 4096, 4096, 64, b"extra!", b"note");
        cd.extend_from_slice(&make_cd_entry(
            b"classes.dex",
            8,
            1200,
            3400,
            8192,
            b"ab",
            b"cdefg",
        ));

        let entries = parse_central_dir(&cd, 2).unwrap();
        assert_eq!(
            entries,
            vec![
                ZipEntry {
                    name: "assets/Core.xxx".into(),
                    method: 0,
                    compressed_size: 4096,
                    uncompressed_size: 4096,
                    local_header_offset: 64,
                },
                ZipEntry {
                    name: "classes.dex".into(),
                    method: 8,
                    compressed_size: 1200,
                    uncompressed_size: 3400,
                    local_header_offset: 8192,
                },
            ]
        );

        assert_eq!(parse_central_dir(&[], 0).unwrap(), vec![]);

        let lossy = make_cd_entry(b"bad/\xffname", 0, 1, 1, 0, b"", b"");
        assert_eq!(
            parse_central_dir(&lossy, 1).unwrap()[0].name,
            "bad/\u{fffd}name"
        );
    }

    #[test]
    fn test_local_data_offset_uses_lfh_extra_len() {
        let lfh = make_lfh(0, 5, 13);
        assert_eq!(parse_local_data_offset(&lfh, 100).unwrap(), 148);
    }

    #[test]
    fn test_zip_rejects_zip64_multidisk_and_compressed() {
        // Tail < 22 and missing signature / mismatched comment length.
        assert!(find_eocd(&[0u8; 21]).is_err());
        assert!(find_eocd(&[0u8; 64]).is_err());
        let mut bad_comment_len = make_eocd(0, 0, 1, 1, 46, 0, b"");
        bad_comment_len[20..22].copy_from_slice(&1u16.to_le_bytes());
        assert!(find_eocd(&bad_comment_len).is_err());

        // Multi-disk EOCD.
        assert!(find_eocd(&make_eocd(1, 0, 1, 1, 46, 0, b"")).is_err());
        assert!(find_eocd(&make_eocd(0, 1, 1, 1, 46, 0, b"")).is_err());
        assert!(find_eocd(&make_eocd(0, 0, 1, 2, 46, 0, b"")).is_err());

        // ZIP64 EOCD sentinels.
        assert!(find_eocd(&make_eocd(0, 0, 1, 1, 46, u32::MAX, b"")).is_err());
        assert!(find_eocd(&make_eocd(0, 0, 1, 1, u32::MAX, 0, b"")).is_err());
        assert!(find_eocd(&make_eocd(0, 0, u16::MAX, u16::MAX, 46, 0, b"")).is_err());

        // Truncated CD (fixed, variable, and huge entry_count with tiny buffer).
        let valid_cd = make_cd_entry(b"a.bin", 0, 1, 1, 0, b"ex", b"cm");
        assert!(parse_central_dir(&valid_cd[..45], 1).is_err());
        assert!(parse_central_dir(&valid_cd[..valid_cd.len() - 1], 1).is_err());
        assert!(parse_central_dir(&[], u16::MAX).is_err());

        // Bad CD signature.
        let mut bad_cd = valid_cd.clone();
        bad_cd[0] = b'X';
        assert!(parse_central_dir(&bad_cd, 1).is_err());

        // Multi-disk CD entry (disk_number_start != 0, including ZIP64 0xFFFF).
        for disk in [1u16, u16::MAX] {
            let mut multi_disk_cd = valid_cd.clone();
            multi_disk_cd[34..36].copy_from_slice(&disk.to_le_bytes());
            assert!(parse_central_dir(&multi_disk_cd, 1).is_err());
        }

        // ZIP64 CD sentinels.
        assert!(parse_central_dir(&make_cd_entry(b"a", 0, 1, 1, u32::MAX, b"", b""), 1).is_err());
        assert!(parse_central_dir(&make_cd_entry(b"a", 0, u32::MAX, 1, 0, b"", b""), 1).is_err());
        assert!(parse_central_dir(&make_cd_entry(b"a", 0, 1, u32::MAX, 0, b"", b""), 1).is_err());

        // LFH < 30, bad sig, compressed (method = 8), and u32 offset overflow.
        assert!(parse_local_data_offset(&[0u8; 29], 0).is_err());
        let mut bad_lfh = make_lfh(0, 0, 0);
        bad_lfh[0] = b'X';
        assert!(parse_local_data_offset(&bad_lfh, 0).is_err());
        assert!(parse_local_data_offset(&make_lfh(8, 0, 0), 0).is_err());
        assert!(parse_local_data_offset(&make_lfh(0, 0, 0), u32::MAX - 10).is_err());
        assert!(parse_local_data_offset(&make_lfh(0, 10, 0), u32::MAX - 35).is_err());
        assert!(parse_local_data_offset(&make_lfh(0, 0, 10), u32::MAX - 35).is_err());
    }
}
