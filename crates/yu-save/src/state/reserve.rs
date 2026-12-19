use yu_diag::Diag;
use yu_model::event::VarSnapshot;
use yu_model::value::VarRef;

use crate::error;
use crate::error::code;
use crate::state::ReservedFact;
use crate::state::SaveState;

impl SaveState {
    pub fn reserve(&mut self, dno: u32, _var: VarRef, snap: &VarSnapshot) -> Result<(), Diag> {
        self.save_calls += 1;
        self.check_reservable_dno(dno)?;
        self.reservations.insert(
            dno,
            ReservedFact::Variable {
                dno,
                snap: snap.clone(),
            },
        );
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
            ReservedFact::Image {
                dno,
                image: image.clone(),
            },
        );
        Ok(())
    }
}
