//! The app mark. The build script draws the program icon with it as well, so
//! this file uses only the standard library.

/// Plate and mark of the program file, before the app takes a theme's accent.
pub const PLATE: [u8; 3] = [100, 224, 193];
pub const INK: [u8; 3] = [11, 38, 35];

/// The mark as straight RGBA, in rows from the top.
pub fn icon(size: u32, plate: [u8; 3], ink: [u8; 3]) -> Vec<u8> {
    let scale = 34. / size as f32;
    let dot = |x: f32, y: f32, cx: f32, cy: f32| (x - cx).hypot(y - cy);
    let line = |x: f32, y: f32, (ax, ay): (f32, f32), (bx, by): (f32, f32)| {
        let (dx, dy) = (bx - ax, by - ay);
        let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
        dot(x, y, ax + t * dx, ay + t * dy)
    };
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    for row in 0..size {
        for col in 0..size {
            let x = (col as f32 + 0.5) * scale;
            let y = (row as f32 + 0.5) * scale;
            let mark = (dot(x, y, 10., 17.) - 3.8)
                .min(dot(x, y, 24., 10.) - 3.2)
                .min(dot(x, y, 24., 24.) - 3.2)
                .min(line(x, y, (10., 17.), (24., 10.)) - 1.1)
                .min(line(x, y, (10., 17.), (24., 24.)) - 1.1);
            // One pixel of smoothing around the mark. The plate is a full square.
            let cover = (0.5 - mark / scale).clamp(0., 1.);
            for i in 0..3 {
                let (from, to) = (f32::from(plate[i]), f32::from(ink[i]));
                pixels.push((from + (to - from) * cover).round() as u8);
            }
            pixels.push(255);
        }
    }
    pixels
}
