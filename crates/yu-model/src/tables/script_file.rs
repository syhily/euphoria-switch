use crate::tables::GroupRec;
use crate::tables::WindowRec;
use crate::tables::wrap_table;
#[derive(Clone, Debug)]
pub struct ScriptFile {
    pub script_id: u32,
    pub version: u32,
    pub groups: Vec<GroupRec>,
    pub windows: Vec<WindowRec>,

    pub(super) first_window: Vec<usize>,

    pub(super) pool: Vec<u8>,

    pub(super) part4: Vec<u8>,

    pub(super) code_offsets: Vec<u32>,

    pub(super) window_offsets: Vec<u32>,
}

impl ScriptFile {
    pub fn parse(script_id: u32, data: &[u8], key: [u8; 4]) -> Result<Self, yu_diag::Diag> {
        let origin = format!("ysbin/yst{script_id:05}.ybn");
        let segs = yu_format::script::ystb::Segments::decrypt(data, &key, origin.as_bytes())
            .map_err(|d| wrap_table(&origin, d))?;
        Self::from_segments(script_id, segs)
    }

    pub fn parse_with_table(
        script_id: u32,
        data: &[u8],
        key: [u8; 4],
        table: &yu_format::script::yscm::CommandTable,
    ) -> Result<Self, yu_diag::Diag> {
        let origin = format!("ysbin/yst{script_id:05}.ybn");
        let segs = yu_format::script::ystb::Segments::decrypt_with_table(data, &key, table, origin.as_bytes())
            .map_err(|d| wrap_table(&origin, d))?;
        Self::from_segments(script_id, segs)
    }

    pub(super) fn from_segments(
        script_id: u32,
        segs: yu_format::script::ystb::Segments,
    ) -> Result<Self, yu_diag::Diag> {
        let count = segs.count as usize;
        let mut groups = Vec::with_capacity(count);
        let mut first_window = Vec::with_capacity(count);
        let mut acc = 0usize;
        for i in 0..count {
            let b = &segs.inst[i * 4..i * 4 + 4];
            let g = GroupRec {
                opcode: b[0],
                window_count: b[1],
                param: u16::from_le_bytes([b[2], b[3]]),
            };
            first_window.push(acc);
            acc += g.window_count as usize;
            groups.push(g);
        }
        let windows: Vec<WindowRec> = segs
            .args_index
            .as_chunks::<12>()
            .0
            .iter()
            .map(|bytes| WindowRec::from_bytes(bytes))
            .collect();
        let code_offsets = segs.code_offsets;
        let mut window_offsets: Vec<u32> = windows.iter().map(|w| w.offset).collect();
        window_offsets.sort_unstable();
        window_offsets.dedup();
        let mut pool = segs.args_data;
        pool.extend_from_slice(&segs.line_numbers);
        Ok(Self {
            script_id,
            version: segs.version,
            groups,
            windows,
            first_window,
            pool,
            part4: segs.line_numbers,
            code_offsets,
            window_offsets,
        })
    }

    pub fn group_count(&self) -> usize {
        self.groups.len()
    }

    pub fn group(&self, pc: usize) -> Option<&GroupRec> {
        self.groups.get(pc)
    }

    pub fn window_start(&self, pc: usize) -> Option<usize> {
        self.first_window.get(pc).copied()
    }

    pub fn group_windows(&self, pc: usize) -> &[WindowRec] {
        let Some(&start) = self.first_window.get(pc) else {
            return &[];
        };
        let n = self.groups[pc].window_count as usize;
        &self.windows[start..start + n]
    }

    pub fn window_payload(&self, w: &WindowRec) -> Option<&[u8]> {
        let start = w.offset as usize;
        let end = start.checked_add(w.length as usize)?;
        self.pool.get(start..end)
    }

    pub fn window_payload_with_tail(&self, w: &WindowRec) -> Option<(&[u8], &[u8])> {
        let start = w.offset as usize;
        let end = start.checked_add(w.length as usize)?;
        let window = self.pool.get(start..end)?;
        let next = self
            .next_window_offset(start)
            .unwrap_or(self.pool.len())
            .min(self.pool.len());
        let tail = self.pool.get(end..next.max(end))?;
        Some((window, tail))
    }

    pub(super) fn next_window_offset(&self, start: usize) -> Option<usize> {
        let index = self
            .window_offsets
            .partition_point(|&offset| (offset as usize) <= start);
        self.window_offsets.get(index).map(|&offset| offset as usize)
    }

    pub fn part4(&self) -> &[u8] {
        &self.part4
    }

    pub fn pool(&self) -> &[u8] {
        &self.pool
    }

    pub fn source_position(&self, pc: usize) -> Option<u32> {
        let off = pc * 4;
        let b = self.part4.get(off..off + 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    #[must_use]
    pub fn is_v2(&self) -> bool {
        yu_format::script::ystb::is_v2(self.version)
    }

    #[must_use]
    pub fn pc_for_code_offset(&self, offset: u32) -> Option<u32> {
        self.code_offsets
            .binary_search(&offset)
            .ok()
            .and_then(|pc| u32::try_from(pc).ok())
    }

    #[must_use]
    pub fn code_offset_at(&self, pc: usize) -> Option<u32> {
        self.code_offsets.get(pc).copied()
    }

    #[must_use]
    pub fn pc_covering_code_offset(&self, offset: u32) -> Option<u32> {
        match self.code_offsets.binary_search(&offset) {
            Ok(pc) => u32::try_from(pc).ok(),
            Err(0) => None,
            Err(next) => u32::try_from(next - 1).ok(),
        }
    }
}
