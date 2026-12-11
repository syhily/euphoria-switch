pub fn decompress(src: &[u8], expected_len: u32) -> Result<Vec<u8>, String> {
    let mut at = 0usize;
    let declared = read_varint(src, &mut at)?;
    if declared != expected_len {
        return Err(format!(
            "Snappy uncompressed length mismatch: varint says {declared}, block header ulen = {expected_len}"
        ));
    }
    let mut out: Vec<u8> = Vec::with_capacity(declared as usize);
    while at < src.len() {
        let tag = src[at];
        at += 1;
        match tag & 0x03 {
            0 => {
               
               
                let field = usize::from(tag >> 2);
                let mut len = field + 1;
                if field >= 60 {
                    let extra = field - 59;
                    if at + extra > src.len() {
                        return Err("Snappy literal length field truncated".to_string());
                    }
                    let mut v: usize = 0;
                    for i in 0..extra {
                        v |= usize::from(src[at + i]) << (8 * i);
                    }
                    at += extra;
                    len = v + 1;
                }
                if at + len > src.len() {
                    return Err("Snappy literal truncated".to_string());
                }
                out.extend_from_slice(&src[at..at + len]);
                at += len;
            }
            kind => {
                let (len, offset) = match kind {
                    1 => {
                        if at >= src.len() {
                            return Err("Snappy 1-byte copy offset truncated".to_string());
                        }
                        let len = usize::from((tag >> 2) & 0x07) + 4;
                        let offset =
                            (usize::from(tag >> 5) << 8) | usize::from(src[at]);
                        at += 1;
                        (len, offset)
                    }
                    2 => {
                        if at + 2 > src.len() {
                            return Err("Snappy 2-byte copy offset truncated".to_string());
                        }
                        let len = usize::from(tag >> 2) + 1;
                        let offset =
                            usize::from(u16::from_le_bytes([src[at], src[at + 1]]));
                        at += 2;
                        (len, offset)
                    }
                    _ => {
                        if at + 4 > src.len() {
                            return Err("Snappy 4-byte copy offset truncated".to_string());
                        }
                        let len = usize::from(tag >> 2) + 1;
                        let offset = usize::try_from(u32::from_le_bytes([
                            src[at],
                            src[at + 1],
                            src[at + 2],
                            src[at + 3],
                        ]))
                        .map_err(|_| "Snappy copy offset exceeds 32 bits".to_string())?;
                        at += 4;
                        (len, offset)
                    }
                };
                if offset == 0 || offset > out.len() {
                    return Err(format!(
                        "Snappy copy offset out of bounds: offset={offset}, {} bytes produced",
                        out.len()
                    ));
                }
                let start = out.len() - offset;
               
               
               
               
                let mut remaining = len;
                while remaining > 0 {
                    let chunk = remaining.min(out.len() - start);
                    out.extend_from_within(start..start + chunk);
                    remaining -= chunk;
                }
            }
        }
    }
    if out.len() != declared as usize {
        return Err(format!(
            "Snappy output length mismatch: declared {declared}, got {}",
            out.len()
        ));
    }
    Ok(out)
}

fn read_varint(src: &[u8], at: &mut usize) -> Result<u32, String> {
    let mut value: u32 = 0;
    for shift in 0..5 {
        let Some(&b) = src.get(*at) else {
            return Err("Snappy varint truncated".to_string());
        };
        *at += 1;
       
       
        if shift == 4 && b > 0x0F {
            return Err("Snappy varint exceeds 32 bits".to_string());
        }
        value |= u32::from(b & 0x7F) << (7 * shift);
        if b & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err("Snappy varint exceeds 5 bytes".to_string())
}

#[must_use]
pub fn compress(src: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(src.len() / 2 + 32);
    write_varint(&mut out, src.len() as u32);
    if src.is_empty() {
        return out;
    }
   
    const BITS: u32 = 14;
    const MAX_COPY: usize = 64;
    let mut table = vec![0u32; 1 << BITS];
    let mut lit = 0usize;

    let mut ip = 0usize;
    while ip + 4 <= src.len() {
        let h = hash4(&src[ip..ip + 4], BITS);
        let cand = table[h] as usize;
        table[h] = (ip + 1) as u32;
        let matched = cand != 0 && {
            let cand = cand - 1;
            cand < ip && src[cand..cand + 4] == src[ip..ip + 4]
        };
        if !matched {
            ip += 1;
            continue;
        }
        let cand = cand - 1;
        let mut len = 4usize;
        while len < MAX_COPY && ip + len < src.len() && src[cand + len] == src[ip + len] {
            len += 1;
        }
        emit_literal(&mut out, &src[lit..ip]);
        emit_copy(&mut out, ip - cand, len);
        ip += len;
        lit = ip;
    }
    emit_literal(&mut out, &src[lit..]);
    out
}

fn hash4(seq: &[u8], bits: u32) -> usize {
    let v = u32::from_le_bytes([seq[0], seq[1], seq[2], seq[3]]);
    ((v.wrapping_mul(0x1e35_a7bd)) >> (32 - bits)) as usize
}

fn write_varint(out: &mut Vec<u8>, mut v: u32) {
    loop {
        let byte = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn emit_literal(out: &mut Vec<u8>, mut bytes: &[u8]) {
    while !bytes.is_empty() {
        let take = bytes.len().min(60);
        out.push(((take - 1) as u8) << 2);
        out.extend_from_slice(&bytes[..take]);
        bytes = &bytes[take..];
    }
}

fn emit_copy(out: &mut Vec<u8>, offset: usize, len: usize) {
    debug_assert!((4..=64).contains(&len));
    debug_assert!(offset >= 1);
    let l = (len - 1) as u8;
    if offset < 2048 && len <= 11 {
       
        out.push(((offset >> 8) as u8) << 5 | ((len - 4) as u8) << 2 | 0x01);
        out.push((offset & 0xFF) as u8);
    } else if offset <= u16::MAX as usize {
       
        out.push(l << 2 | 0x02);
        out.extend_from_slice(&(offset as u16).to_le_bytes());
    } else {
       
        out.push(l << 2 | 0x03);
        out.extend_from_slice(&(offset as u32).to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

   
    fn literal_block(raw: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut n = raw.len() as u32;
        loop {
            let byte = (n & 0x7F) as u8;
            n >>= 7;
            if n == 0 {
                out.push(byte);
                break;
            }
            out.push(byte | 0x80);
        }
        let mut rest = raw;
        while !rest.is_empty() {
            let take = rest.len().min(60);
            out.push(((take - 1) as u8) << 2);
            out.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
        }
        out
    }

   
    #[test]
    fn compress_roundtrips_through_decoder() {
       
        let mut cases: Vec<Vec<u8>> = Vec::new();
        cases.push(b"abcdefgh".repeat(400));
        cases.push((0..5000u32).map(|i| (i * 37 + 11) as u8).collect());
        let mut long = vec![0u8; 70000];
        for (i, b) in long.iter_mut().enumerate() {
            *b = (i % 251) as u8;
        }
        let head = [long[0], long[1], long[2], long[3]];
        long[69996..70000].copy_from_slice(&head);

        cases.push(long);
        for raw in cases {
            let block = compress(&raw);
            assert_eq!(decompress(&block, raw.len() as u32).unwrap(), raw);
            assert!(block.len() < raw.len() + raw.len() / 8 + 16, "encoding must not inflate much");
        }
    }

   
    #[test]
    fn official_block_recompresses_losslessly() {
       
        let raw = b"abababab".to_vec();
        let block = compress(&raw);
        assert_eq!(decompress(&block, raw.len() as u32).unwrap(), raw);
    }

    #[test]
    fn literal_only_roundtrip() {
        let raw: Vec<u8> = (0..200u32).map(|i| (i * 7) as u8).collect();
        let block = literal_block(&raw);
        assert_eq!(decompress(&block, raw.len() as u32).unwrap(), raw);
    }

    #[test]
    fn copy_op_with_overlap() {
       
        let mut block = vec![8];

        block.push(1 << 2);

        block.extend_from_slice(b"ab");
       
        block.push((5 << 2) | 0x02);
        block.extend_from_slice(&2u16.to_le_bytes());
        assert_eq!(decompress(&block, 8).unwrap(), b"abababab");
    }

    #[test]
    fn rejects_wrong_declared_length_and_bad_offset() {
        let mut block = literal_block(b"hello");
        block[0] = 6;

        assert!(decompress(&block, 6).is_err());
       
        let bad = vec![4u8, (1 << 2) | 0x02, 9, 0];
        assert!(decompress(&bad, 4).is_err());
    }
}
