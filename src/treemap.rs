//! Kvadratisk treemap (Bruls, Huizing og van Wijk).

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Verdiene må være sortert synkende. Gir ett rektangel per verdi.
pub fn layout(values: &[f64], area: R) -> Vec<R> {
    let total: f64 = values.iter().sum();
    let mut out = Vec::with_capacity(values.len());
    if total <= 0.0 || area.w <= 0.0 || area.h <= 0.0 {
        return vec![R { w: 0.0, h: 0.0, ..area }; values.len()];
    }
    let scale = area.w as f64 * area.h as f64 / total;
    let (mut free, mut i) = (area, 0);
    while i < values.len() {
        let side = free.w.min(free.h).max(1e-3) as f64;
        let worst = |sum: f64, max: f64, min: f64| {
            let s2 = sum * sum;
            (side * side * max / s2).max(s2 / (side * side * min.max(1e-9)))
        };
        let max = values[i] * scale;
        let (mut sum, mut end) = (max, i + 1);
        while end < values.len() {
            let v = values[end] * scale;
            if worst(sum + v, max, v) > worst(sum, max, values[end - 1] * scale) {
                break;
            }
            sum += v;
            end += 1;
        }
        let thick = (sum / side) as f32;
        let mut pos = 0.0f32;
        for v in &values[i..end] {
            let len = if sum > 0.0 { (v * scale / sum * side) as f32 } else { 0.0 };
            out.push(if free.w >= free.h {
                R { x: free.x, y: free.y + pos, w: thick, h: len }
            } else {
                R { x: free.x + pos, y: free.y, w: len, h: thick }
            });
            pos += len;
        }
        if free.w >= free.h {
            free.x += thick;
            free.w = (free.w - thick).max(0.0);
        } else {
            free.y += thick;
            free.h = (free.h - thick).max(0.0);
        }
        i = end;
    }
    out
}
