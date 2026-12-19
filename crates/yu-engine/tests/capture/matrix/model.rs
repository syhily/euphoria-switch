mod atlas_bitmap;
mod blend_transform;
mod compose;
mod group_screen;
mod picture_layers;
use super::Model;
use super::Step;
use crate::matrix::Step::*;

impl Model {
    pub(super) fn new((w, h): (usize, usize), seed: u64) -> Self {
        Self {
            w,
            h,
            asset_seeds: [seed; 4],
            layers: Default::default(),
            sizes: [(w, h); 4],
            scale_bases: Default::default(),
            visible: [true; 4],
            pending_visible: [false; 4],
            pending_visible_dirty: [false; 4],
            alpha: [256; 4],
            pending_alpha: [0; 4],
            pending_alpha_dirty: [false; 4],
            children: [None; 2],
            tile: None,
            nested: None,
            scale: (1, 1),
            linear: false,
            group_alpha: 256,
            mode: 0,
            cropped: false,
            transition: None,
            mask: None,
            screen_group: None,
            z: [0; 4],
            created: [0; 4],
            pos: [(0, 0); 4],
            alpha_aware: [false; 4],
            asset_alpha: [None; 4],
            clock: 0,
            group_created: 0,
            bitmap: None,
            pending_bitmap: None,
            tinted: false,
        }
    }

    pub(super) fn flush_ea(&mut self) {
        for i in 0..4 {
            if self.pending_visible_dirty[i] {
                self.visible[i] = self.pending_visible[i];
                self.pending_visible_dirty[i] = false;
            }
            if self.pending_alpha_dirty[i] {
                self.alpha[i] = self.pending_alpha[i];
                self.pending_alpha_dirty[i] = false;
            }
        }
    }

    pub(super) fn execute(&mut self, step: Step) -> Option<()> {
        if matches!(step, GroupCopy(..) | ScreenCopy(_) | ScreenCopyRegion(..)) {
            self.flush_ea();
        }
        match step {
            ColdBitmapAtlas(..) | ColdFullCopy(..) | ColdCellCopy(..) | BitmapAtlas(..) | BitmapTint(..)
            | CellTint(..) | CellDraw(..) | BitmapDraw(..) | BitmapEnd => self.execute_atlas_bitmap(step)?,
            Picture { .. }
            | FreezePicture(..)
            | ShowPicture(..)
            | TintPicture(..)
            | NestedImage(..)
            | Mode(..)
            | AffinePicture(..)
            | GroupAlpha(..)
            | PlaceGroup(..)
            | DropNested
            | TransitionMask(..)
            | Transition(..)
            | GroupTransition(..)
            | ScreenTile(..)
            | ScreenCopy(..)
            | ScreenCopyRegion(..) => self.execute_picture_layers(step)?,
            Text(..) | PageClear(..) | GroupText(..) | GroupBitmap | Child(..) | Tint(..) | GroupCopy(..)
            | DropGroup | Create(..) | Scale4(..) | Scale(..) | ScaleTo(..) | Canvas(..) | End(..) => {
                self.execute_group_and_screen(step)?
            }
            Mask(..) | Merge(..) | Alpha(..) | Show(..) | Copy(..) | Swap(..) | Rotate(..) | Priority(..)
            | Modify(..) | Render => self.execute_blend_and_transform(step)?,
        }
        Some(())
    }

    pub(super) fn born(&mut self, i: usize) {
        if self.layers[i].is_none() {
            self.created[i] = self.clock;
            self.clock += 1;
            self.z[i] = 0;
            self.pos[i] = (0, 0);
            self.alpha_aware[i] = false;
            self.asset_alpha[i] = None;
        }
    }

    pub(super) fn born_by_cgact(&mut self, i: usize) {
        if self.layers[i].is_none() {
            self.born(i);
            self.z[i] = 1;
        }
    }

    pub(super) fn copy_flag(&mut self, src: usize, dst: usize) {
        if let Some(flag) = self.asset_alpha[src] {
            self.alpha_aware[src] = flag;
        }
        self.alpha_aware[dst] = self.alpha_aware[src];
        self.asset_alpha[dst] = None;
    }
}
