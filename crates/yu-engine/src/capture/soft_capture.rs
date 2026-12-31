use std::cell::Ref;
use std::cell::RefCell;
use std::cell::RefMut;
use std::rc::Rc;

use yu_render::core::TextureStore;

pub struct GfxCapture {
    pub(crate) textures: Rc<RefCell<TextureStore>>,
}

impl GfxCapture {
    pub fn new(textures: TextureStore) -> Self {
        Self::with_store(Rc::new(RefCell::new(textures)))
    }

    pub fn with_store(textures: Rc<RefCell<TextureStore>>) -> Self {
        Self { textures }
    }

    pub fn textures(&self) -> Ref<'_, TextureStore> {
        self.textures.borrow()
    }

    pub fn textures_mut(&self) -> RefMut<'_, TextureStore> {
        self.textures.borrow_mut()
    }
}
