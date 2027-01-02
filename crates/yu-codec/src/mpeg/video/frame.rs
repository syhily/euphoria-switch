pub struct Plane<'a> {
    pub width: usize,
    pub height: usize,
    pub data: &'a [u8],
}
pub struct Frame<'a> {
    pub time: f64,
    pub width: usize,
    pub height: usize,
    pub y: Plane<'a>,
    pub cr: Plane<'a>,
    pub cb: Plane<'a>,
}
