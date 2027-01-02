use crate::mpeg::audio::header::FrameHeader;

const MAX_FREE_FORMAT_FRAME_LEN: usize = 2304;

const MAX_SYNC_CHECKS: i32 = 10;

pub(super) fn header_confirmed(header: &FrameHeader, input: &[u8], frame_len: i32) -> bool {
    let mut at = 0;
    for matched in 0..MAX_SYNC_CHECKS {
        let Some(next) = FrameHeader::parse(&input[at..]) else {
            return matched > 0;
        };
        at += (next.frame_len(frame_len) + next.padding()) as usize;
        if at + FrameHeader::LEN > input.len() {
            return matched > 0;
        }
        if !header.matches(&input[at..]) {
            return false;
        }
    }
    true
}

pub(super) fn find_frame(input: &[u8], free_format_len: &mut i32) -> (usize, i32) {
    let len = input.len();
    for offset in 0..len.saturating_sub(FrameHeader::LEN) {
        let Some(header) = FrameHeader::parse(&input[offset..]) else {
            continue;
        };
        let mut frame_len = header.frame_len(*free_format_len);
        let mut frame_with_padding = frame_len + header.padding();
        let mut probe = FrameHeader::LEN;
        while frame_len == 0 && probe < MAX_FREE_FORMAT_FRAME_LEN && offset + 2 * probe < len - FrameHeader::LEN {
            if header.matches(&input[offset + probe..]) {
                let candidate = probe as i32 - header.padding();
                let next_with_padding =
                    candidate + FrameHeader::parse(&input[offset + probe..]).map_or(0, |next| next.padding());
                if offset + probe + next_with_padding as usize + FrameHeader::LEN > len
                    || !header.matches(&input[offset + probe + next_with_padding as usize..])
                {
                    probe += 1;
                    continue;
                }
                frame_with_padding = probe as i32;
                frame_len = candidate;
                *free_format_len = candidate;
            }
            probe += 1;
        }
        if (frame_len != 0
            && offset + frame_with_padding as usize <= len
            && header_confirmed(&header, &input[offset..], frame_len))
            || (offset == 0 && frame_with_padding as usize == len)
        {
            return (offset, frame_with_padding);
        }
        *free_format_len = 0;
    }
    (len, 0)
}
