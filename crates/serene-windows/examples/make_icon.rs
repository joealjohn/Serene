//! Writes the app icon file. Run: cargo run -p serene-windows --example make_icon -- <file.ico>
fn main() {
    let file = std::env::args().nth(1).expect("where to write the icon");
    let sizes = [16u32, 20, 24, 32, 40, 48, 64, 256];
    let pics: Vec<Vec<u8>> = sizes.iter().map(|s| serene_windows::draw::icon(*s).encode_png().unwrap()).collect();
    let mut out = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut at = 6 + 16 * sizes.len() as u32;
    for (s, p) in sizes.iter().zip(&pics) {
        let side = if *s == 256 { 0 } else { *s as u8 };
        out.extend([side, side, 0, 0, 1, 0, 32, 0]);
        out.extend((p.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        at += p.len() as u32;
    }
    pics.iter().for_each(|p| out.extend(p));
    std::fs::write(&file, out).unwrap();
    // A large one for web pages and shops.
    serene_windows::draw::icon(1024).save_png(std::path::Path::new(&file).with_extension("png")).unwrap();
}
