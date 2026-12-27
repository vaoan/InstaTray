//! Writes the icon cases used to compare with AeroIcon.java: `cargo run -p instatray-icon --example cases -- DIR`
use instatray_icon::{render, render_tray_arrow, Palette, TRAY_PX};

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("output dir"));
    std::fs::create_dir_all(&dir).unwrap();
    let cases: [(&str, Palette, Option<&str>, f32); 10] = [
        ("idle", Palette::IDLE, None, -1.0),
        ("ig_0", Palette::INSTAGRAM, Some("45%"), 0.0),
        ("ig_45", Palette::INSTAGRAM, Some("45%"), 0.45),
        ("ig_100", Palette::INSTAGRAM, Some("45%"), 1.0),
        ("yt_0", Palette::YOUTUBE, Some("45%"), 0.0),
        ("yt_45", Palette::YOUTUBE, Some("45%"), 0.45),
        ("yt_100", Palette::YOUTUBE, Some("45%"), 1.0),
        ("yt_3", Palette::YOUTUBE, Some("3"), 0.45),
        ("tw_9plus", Palette::TWITCH, Some("9+"), 0.6),
        ("ig_unknown", Palette::INSTAGRAM, None, -1.0),
    ];
    for size in [TRAY_PX, TRAY_PX * 4] {
        for (name, p, badge, progress) in cases {
            std::fs::write(dir.join(format!("{name}_{size}.png")), render(size, p, badge, progress)).unwrap();
        }
        std::fs::write(dir.join(format!("arrow_{size}.png")), render_tray_arrow(size)).unwrap();
    }
}
