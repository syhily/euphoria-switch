use yu_model::expr::RawInstr;

use crate::vm::plan::wire::record;

#[derive(Default)]
pub struct WindowPlans {
    pub spans: Vec<(u32, u32)>,
    records: Vec<u32>,
}

impl WindowPlans {
    #[cfg(yu_aot)]
    pub(super) fn len(&self) -> usize {
        self.spans.len()
    }

    pub fn push(&mut self, bytes: &[u8]) {
        let Ok(ops) = yu_model::expr::decode(bytes) else {
            self.spans.push((0, u32::MAX));
            return;
        };
        let start = u32::try_from(self.records.len()).expect("AOT record offset");
        for op in &ops {
            let len = u16::try_from(op.payload.len()).expect("YBN operand length");
            self.records.push((u32::from(len) << 8) | u32::from(op.op));
        }
        self.spans.push((start, ops.len() as u32));
    }

    pub fn materialize(&self, index: usize, bytes: &[u8]) -> Option<std::rc::Rc<[RawInstr]>> {
        let &(start, count) = self.spans.get(index)?;
        if count == u32::MAX {
            return None;
        }
        let start = start as usize;
        let records = self.records.get(start..start.checked_add(count as usize)?)?;
        let mut offset = 0usize;
        let mut ops = Vec::with_capacity(records.len());
        for &rec in records {
            let begin = offset.checked_add(3)?;
            let end = begin.checked_add((rec >> 8) as usize)?;
            ops.push(RawInstr {
                offset,
                op: rec as u8,
                payload: bytes.get(begin..end)?.to_vec(),
            });
            offset = end;
        }
        (offset == bytes.len()).then(|| ops.into())
    }
}

record!(WindowPlans { spans, records });
