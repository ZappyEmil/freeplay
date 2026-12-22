//! Draws the icon from the same code as the window and writes `assets/spillrom.ico`.
//! Afterwards `tools/resource.ps1` compiles it into `assets/spillrom.res`.

fn png(n: u32) -> Vec<u8> {
    let (px, n) = spillrom::ui::theme::icon(n);
    let mut out = vec![];
    let mut e = png::Encoder::new(&mut out, n, n);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(&px).unwrap();
    out
}

fn main() {
    let all: Vec<(u32, Vec<u8>)> = [16, 20, 24, 32, 40, 48, 64, 128, 256].map(|n| (n, png(n))).into();
    let mut ico = vec![0, 0, 1, 0, all.len() as u8, 0];
    let mut at = 6 + 16 * all.len() as u32;
    for (n, d) in &all {
        // 256 is written as zero.
        ico.extend([*n as u8, *n as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend((d.len() as u32).to_le_bytes());
        ico.extend(at.to_le_bytes());
        at += d.len() as u32;
    }
    all.iter().for_each(|x| ico.extend(&x.1));
    std::fs::write("assets/spillrom.ico", ico).unwrap();
    std::fs::create_dir_all("docs/images").unwrap();
    std::fs::write("docs/images/icon.png", &all.last().unwrap().1).unwrap();
}
