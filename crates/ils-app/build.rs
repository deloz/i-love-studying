use std::env;
use std::error::Error;
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};

const ICON_PATHS: &[&str] = &[
    "../../assets/icons/icon-16.png",
    "../../assets/icons/icon-32.png",
    "../../assets/icons/icon-48.png",
    "../../assets/icons/icon-128.png",
];

struct RgbaFrame {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=build.rs");
    for rel in ICON_PATHS {
        println!("cargo:rerun-if-changed={rel}");
    }

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }

    embed_windows_icon()
}

fn embed_windows_icon() -> Result<(), Box<dyn Error>> {
    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").ok_or("missing CARGO_MANIFEST_DIR")?);
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").ok_or("missing OUT_DIR")?);

    let mut frames = Vec::with_capacity(ICON_PATHS.len());
    for rel in ICON_PATHS {
        frames.push(decode_png_frame(&manifest_dir.join(rel))?);
    }

    let ico_bytes = encode_ico(&frames)?;
    let ico_path = out_dir.join("app.ico");
    let rc_path = out_dir.join("app.rc");

    fs::write(&ico_path, ico_bytes)?;
    // Use a bare filename so `rc.exe` resolves it via `/I <OUT_DIR>` without backslash escaping.
    // Omit `RT_MANIFEST` because `gpui` already embeds `1 RT_MANIFEST`.
    fs::write(&rc_path, "1 ICON \"app.ico\"\n")?;

    embed_resource::compile(&rc_path, embed_resource::NONE).manifest_required()?;
    Ok(())
}

fn decode_png_frame(path: &Path) -> Result<RgbaFrame, Box<dyn Error>> {
    let file = File::open(path)?;
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let buffer_size = reader
        .output_buffer_size()
        .ok_or_else(|| format!("invalid PNG output size: {}", path.display()))?;
    let mut buffer = vec![0_u8; buffer_size];
    let info = reader.next_frame(&mut buffer)?;

    if !(1..=256).contains(&info.width) || !(1..=256).contains(&info.height) {
        return Err(format!(
            "icon dimensions out of 1..=256 range for {}: {}x{}",
            path.display(),
            info.width,
            info.height
        )
        .into());
    }

    let bytes = buffer
        .get(..info.buffer_size())
        .ok_or_else(|| format!("truncated PNG frame buffer: {}", path.display()))?;
    let rgba = match info.color_type {
        png::ColorType::Rgba => bytes.to_vec(),
        png::ColorType::Rgb => bytes
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect(),
        other => {
            return Err(
                format!("unsupported PNG color type {other:?} in {}", path.display()).into(),
            );
        }
    };

    Ok(RgbaFrame {
        width: info.width,
        height: info.height,
        rgba,
    })
}

fn encode_dib_entry(frame: &RgbaFrame) -> Result<Vec<u8>, Box<dyn Error>> {
    let width = usize::try_from(frame.width)?;
    let height = usize::try_from(frame.height)?;
    let xor_row_bytes = width.checked_mul(4).ok_or("XOR row overflow")?;
    let xor_size = xor_row_bytes
        .checked_mul(height)
        .ok_or("XOR size overflow")?;
    let and_row_bytes = width
        .div_ceil(32)
        .checked_mul(4)
        .ok_or("AND row overflow")?;
    let and_size = and_row_bytes
        .checked_mul(height)
        .ok_or("AND size overflow")?;
    let image_size = xor_size.checked_add(and_size).ok_or("DIB size overflow")?;

    let mut dib = Vec::with_capacity(40 + image_size);
    // BITMAPINFOHEADER (40 bytes, little-endian).
    dib.extend_from_slice(&40_u32.to_le_bytes());
    dib.extend_from_slice(&i32::try_from(frame.width)?.to_le_bytes());
    // Double height covers both the XOR color bitmap and the 1bpp AND mask.
    dib.extend_from_slice(
        &i32::try_from(frame.height.checked_mul(2).ok_or("height overflow")?)?.to_le_bytes(),
    );
    dib.extend_from_slice(&1_u16.to_le_bytes());
    dib.extend_from_slice(&32_u16.to_le_bytes());
    dib.extend_from_slice(&0_u32.to_le_bytes());
    dib.extend_from_slice(&u32::try_from(image_size)?.to_le_bytes());
    dib.extend_from_slice(&0_i32.to_le_bytes());
    dib.extend_from_slice(&0_i32.to_le_bytes());
    dib.extend_from_slice(&0_u32.to_le_bytes());
    dib.extend_from_slice(&0_u32.to_le_bytes());

    // Bottom-up 32bpp BGRA XOR bitmap.
    for y in (0..height).rev() {
        let start = y.checked_mul(xor_row_bytes).ok_or("row start overflow")?;
        let end = start.checked_add(xor_row_bytes).ok_or("row end overflow")?;
        let row = frame.rgba.get(start..end).ok_or("RGBA row out of bounds")?;
        for &[r, g, b, a] in row.as_chunks::<4>().0 {
            if a == 0 {
                dib.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                dib.extend_from_slice(&[b, g, r, a]);
            }
        }
    }

    // Bottom-up DWORD-aligned 1bpp AND transparency mask.
    for y in (0..height).rev() {
        let start = y.checked_mul(xor_row_bytes).ok_or("row start overflow")?;
        let end = start.checked_add(xor_row_bytes).ok_or("row end overflow")?;
        let row = frame.rgba.get(start..end).ok_or("RGBA row out of bounds")?;
        let mut mask_row = vec![0_u8; and_row_bytes];
        for (x, &[_, _, _, a]) in row.as_chunks::<4>().0.iter().enumerate() {
            if a == 0
                && let Some(byte) = mask_row.get_mut(x / 8)
            {
                *byte |= 1_u8 << (7 - (x % 8));
            }
        }
        dib.extend_from_slice(&mask_row);
    }

    Ok(dib)
}

fn encode_ico(frames: &[RgbaFrame]) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut entries = Vec::with_capacity(frames.len());
    let mut total_payload = 0_usize;
    for frame in frames {
        let dib = encode_dib_entry(frame)?;
        total_payload = total_payload
            .checked_add(dib.len())
            .ok_or("ICO payload overflow")?;
        entries.push((frame.width, frame.height, dib));
    }

    let header_size = 6_usize
        .checked_add(entries.len().checked_mul(16).ok_or("ICO header overflow")?)
        .ok_or("ICO header overflow")?;
    let mut out = Vec::with_capacity(header_size.saturating_add(total_payload));

    // ICONDIR header (6 bytes).
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&u16::try_from(entries.len())?.to_le_bytes());

    let mut offset = header_size;
    for (width, height, dib) in &entries {
        let w = if *width == 256 {
            0_u8
        } else {
            u8::try_from(*width)?
        };
        let h = if *height == 256 {
            0_u8
        } else {
            u8::try_from(*height)?
        };
        out.extend_from_slice(&[w, h, 0, 0]);
        out.extend_from_slice(&1_u16.to_le_bytes());
        out.extend_from_slice(&32_u16.to_le_bytes());
        out.extend_from_slice(&u32::try_from(dib.len())?.to_le_bytes());
        out.extend_from_slice(&u32::try_from(offset)?.to_le_bytes());
        offset = offset.checked_add(dib.len()).ok_or("ICO offset overflow")?;
    }

    for (_, _, dib) in &entries {
        out.extend_from_slice(dib);
    }

    Ok(out)
}
