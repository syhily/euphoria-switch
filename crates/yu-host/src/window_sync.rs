use yu_engine::engine::Engine;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WindowHostRequests {
    pub minimize: Option<i64>,
    pub maximize: Option<bool>,
    pub resize: (Option<u32>, Option<u32>),
    pub pos: Option<(i64, i64)>,
    pub focus: bool,
    pub flash: Option<(i64, i64)>,
}

pub fn take_main_window_requests(engine: &mut Engine) -> WindowHostRequests {
    engine
        .take_window_host_requests()
        .into_iter()
        .find(|w| w.number == 0)
        .map_or_else(WindowHostRequests::default, |w| WindowHostRequests {
            minimize: w.minimize_req,
            maximize: w.maximize_req,
            resize: w.client_resize_req.unwrap_or((None, None)),
            pos: w.pos_req,
            focus: w.focus_req,
            flash: w.flash_req,
        })
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowResizeContext {
    pub current: (u32, u32),
    pub logical: (u32, u32),
    pub fullscreen: bool,
    pub maximized: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct HostStateSnapshot {
    pub minimized: bool,
    pub maximized: bool,
    pub active: bool,
    pub client_size: (u32, u32),
    pub pos: (i64, i64),
}

pub fn report_host_window_state(engine: &Engine, snapshot: HostStateSnapshot) {
    engine.set_window_host_state(
        0,
        yu_gfx::WindowHostState {
            minimized: Some(snapshot.minimized),
            maximized: Some(snapshot.maximized),
            fullscreen: None,
            caption: None,
            active: Some(snapshot.active),
            client_size: Some(yu_gfx::SizeU32 {
                width: snapshot.client_size.0,
                height: snapshot.client_size.1,
            }),
            pos: Some(snapshot.pos),
        },
    );
}

pub fn resolve_client_resize(req: (Option<u32>, Option<u32>), ctx: WindowResizeContext) -> Option<(u32, u32)> {
    if ctx.fullscreen || ctx.maximized {
        return None;
    }
    let (cur_w, cur_h) = ctx.current;
    let lw = u64::from(ctx.logical.0.max(1));
    let lh = u64::from(ctx.logical.1.max(1));
    let (cw, ch) = req;
    let target = match (cw, ch) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, (lh * u64::from(w) / lw) as u32),
        (None, Some(h)) => ((lw * u64::from(h) / lh) as u32, h),
        (None, None) => (cur_w, cur_h),
    };
    let target = (target.0.clamp(16, 8192), target.1.clamp(16, 8192));
    if target.0 == 0 || target.1 == 0 || target == (cur_w, cur_h) {
        None
    } else {
        Some(target)
    }
}
