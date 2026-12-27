//! Build-time icon files (build.sh):
//!   instatray-icon iconset DIR   PNG set for iconutil (16…512 pt, @1x and @2x)
//!   instatray-icon ico FILE      Windows icon: the idle tile at 16…256 px, PNG-compressed (Vista and later)
//! and for the repository's pictures of the icons:
//!   instatray-icon sheet DIR     icon-states.png and icon-palettes.png

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.as_slice() {
        [cmd, dir] if cmd == "iconset" => iconset(Path::new(dir)),
        [cmd, file] if cmd == "ico" => std::fs::write(file, ico(&[16, 24, 32, 48, 64, 128, 256])),
        [cmd, dir] if cmd == "sheet" => sheet(Path::new(dir)),
        _ => {
            eprintln!("usage: instatray-icon iconset DIR | ico FILE | sheet DIR");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("instatray-icon: {e}");
            ExitCode::FAILURE
        }
    }
}

fn iconset(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for size in [16, 32, 128, 256, 512] {
        std::fs::write(dir.join(format!("icon_{size}x{size}.png")), instatray_icon::render_idle(size))?;
        std::fs::write(dir.join(format!("icon_{size}x{size}@2x.png")), instatray_icon::render_idle(size * 2))?;
    }
    Ok(())
}

fn sheet(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join("icon-states.png"), instatray_icon::sheet::states())?;
    std::fs::write(dir.join("icon-palettes.png"), instatray_icon::sheet::palettes())
}

/// ICONDIR + one ICONDIRENTRY per size + the PNGs, little-endian.
fn ico(sizes: &[u32]) -> Vec<u8> {
    let pngs: Vec<Vec<u8>> = sizes.iter().map(|s| instatray_icon::render_idle(*s)).collect();
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // icon
    out.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (size, png) in sizes.iter().zip(&pngs) {
        let side = if *size >= 256 { 0 } else { *size as u8 }; // 0 means 256
        out.extend_from_slice(&[side, side, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for png in &pngs {
        out.extend_from_slice(png);
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn ico_directory_points_at_each_png() {
        let bytes = super::ico(&[16, 256]);
        assert_eq!(&bytes[..6], &[0, 0, 1, 0, 2, 0]);
        let entry = |i: usize| &bytes[6 + 16 * i..6 + 16 * (i + 1)];
        assert_eq!(entry(0)[0], 16);
        assert_eq!(entry(1)[0], 0, "256 is written as 0");
        for i in 0..2 {
            let len = u32::from_le_bytes(entry(i)[8..12].try_into().unwrap()) as usize;
            let at = u32::from_le_bytes(entry(i)[12..16].try_into().unwrap()) as usize;
            assert_eq!(&bytes[at + 1..at + 4], b"PNG");
            assert!(at + len <= bytes.len());
        }
    }
}
