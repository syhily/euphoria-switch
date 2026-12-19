use yu_diag::Diag;
use yu_model::event::VarSnapshot;
use yu_model::value::ElemType;
use yu_model::value::VarRef;

use crate::error;
use crate::error::code;
use crate::state::ReservedFact;
use crate::state::SaveState;

impl SaveState {
    pub fn reserve(&mut self, dno: u32, var: VarRef, snap: &VarSnapshot) -> Result<(), Diag> {
        self.save_calls += 1;
        self.check_reservable_dno(dno)?;
        self.reservations.insert(
            dno,
            ReservedFact {
                dno,
                btype: 0,
                var_id: var.id,
                snap: Some(snap.clone()),
                subs: Vec::new(),
                image: None,
            },
        );
        self.staged_dnos.insert(dno);
        self.staged_blocks.insert(dno);
        Ok(())
    }

    pub fn reserve_group(
        &mut self,
        dno: u32,
        _ty: ElemType,
        _group: u8,
        vars: &[(u16, VarSnapshot)],
    ) -> Result<(), Diag> {
        self.save_calls += 1;
        self.check_reservable_dno(dno)?;
        self.reservations.insert(
            dno,
            ReservedFact {
                dno,
                btype: 2,
                var_id: 0,
                snap: None,
                subs: vars.to_vec(),
                image: None,
            },
        );
        self.staged_dnos.insert(dno);
        self.staged_blocks.insert(dno);
        Ok(())
    }

    pub fn reserve_image(&mut self, dno: u32, image: &yu_model::event::CapturedImage) -> Result<(), Diag> {
        self.save_calls += 1;
        self.check_reservable_dno(dno)?;
        let expected = image.len_bytes();
        if image.rgba.len() != expected || expected == 0 {
            return Err(error::recoverable(
                code::IMAGE_SHAPE,
                format!(
                    "invalid SAVE[ID] image shape: {}x{} needs {} bytes, has {}",
                    image.width,
                    image.height,
                    expected,
                    image.rgba.len()
                ),
            ));
        }
        self.reservations.insert(
            dno,
            ReservedFact {
                dno,
                btype: 1,
                var_id: 0,
                snap: None,
                subs: Vec::new(),
                image: Some(image.clone()),
            },
        );
        self.staged_dnos.insert(dno);
        self.staged_blocks.insert(dno);
        Ok(())
    }

    pub(crate) fn check_reservable_dno(&self, dno: u32) -> Result<(), Diag> {
        let limit = self.dno_limit();
        if dno > limit {
            return Err(error::recoverable(
                code::ARG_RANGE,
                format!("SAVE DNO={dno} out of range (0..={limit})"),
            ));
        }
        if self.duplicate_dno_error && self.staged_dnos.contains(&dno) {
            return Err(error::recoverable(
                code::ARG_RANGE,
                format!(
                    "SAVE DNO={dno} with MEM is reserved twice in the same flush window\
                     (official SAVE handler duplicate check simply returns -1, does not overwrite the previous block)"
                ),
            ));
        }
        Ok(())
    }
}
