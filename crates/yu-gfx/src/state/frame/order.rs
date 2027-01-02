use crate::layer::LayerId;
use crate::state::GfxState;
use crate::state::Node;

impl GfxState {
    pub fn child_order(&self, node: &Node) -> std::rc::Rc<[LayerId]> {
        if let Some(hit) = node.order.borrow().as_ref() {
            return std::rc::Rc::clone(hit);
        }
        let sorted = self.tree.build_order(&node.children);
        *node.order.borrow_mut() = Some(std::rc::Rc::clone(&sorted));
        sorted
    }
}
