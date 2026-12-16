//! Radiance `.hdr` (RGBE / XYZE) decoder, energy-preserving downsampler, and RLE encoder.
//!
//! Used to import arbitrary user HDRI panoramas (including 4K/8K Poly Haven `.hdr` files) into
//! Trigon's studio and embed compact, bounded `.hdr` copies inside `.trigon` documents.

use crate::{
    Error, Result,
    env::{Environment, MAX_RADIANCE},
};

/// Largest raw `.hdr` file admitted on import (64 MiB covers 8K RLE panoramas).
pub const MAX_IMPORT_BYTES: usize = 64 * 1024 * 1024;
/// Largest raw `.hdr` dimensions admitted on import before downsampling.
pub const MAX_IMPORT_WIDTH: u32 = 8192;
pub const MAX_IMPORT_HEIGHT: u32 = 4096;
/// Maximum dimensions stored inside a `.trigon` document (fast GPU upload + <= ~2 MiB RLE).
pub const EMBED_MAX_WIDTH: u32 = 1024;
pub const EMBED_MAX_HEIGHT: u32 = 512;
const MAX_HEADER_BYTES: usize = 64 * 1024;

/// Decodes an imported Radiance `.hdr` file, downsamples it with energy-preserving box filtering
/// if larger than `1024 × 512`, and returns the decoded [`Environment`] alongside compact RLE
/// `.hdr` bytes suitable for embedding in `.trigon`.
pub fn import_hdr_bytes(bytes: &[u8]) -> Result<(Environment, Vec<u8>)> {
    let (mut w, mut h, mut pixels) = decode_raw(bytes)?;
    if w > EMBED_MAX_WIDTH || h > EMBED_MAX_HEIGHT {
        let (nw, nh, down) = downsample(w, h, &pixels, EMBED_MAX_WIDTH, EMBED_MAX_HEIGHT);
        w = nw;
        h = nh;
        pixels = down;
    }
    let env = Environment::from_pixels(w, h, pixels)?;
    let encoded = encode_hdr(env.width(), env.height(), env.pixels())?;
    Ok((env, encoded))
}

/// Decodes a Radiance `.hdr` file (already within [`crate::env::MAX_WIDTH`] × [`crate::env::MAX_HEIGHT`],
/// or downsampled if larger) into an [`Environment`].
pub fn decode_hdr_environment(bytes: &[u8]) -> Result<Environment> {
    let (mut w, mut h, mut pixels) = decode_raw(bytes)?;
    if w > crate::env::MAX_WIDTH || h > crate::env::MAX_HEIGHT {
        let (nw, nh, down) = downsample(w, h, &pixels, crate::env::MAX_WIDTH, crate::env::MAX_HEIGHT);
        w = nw;
        h = nh;
        pixels = down;
    }
    Environment::from_pixels(w, h, pixels)
}

/// Encodes linear RGB pixels (row-major from top `+Z`) as a standard 32-bit RLE Radiance `.hdr`.
pub fn encode_hdr(width: u32, height: u32, pixels: &[[f32; 3]]) -> Result<Vec<u8>> {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || pixels.len() != w.saturating_mul(h) {
        return Err(Error::InvalidRequest("invalid HDR dimensions for encoding".into()));
    }
    let header = format!("#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y {height} +X {width}\n");
    let mut out = Vec::with_capacity(header.len() + w * h * 4);
    out.extend_from_slice(header.as_bytes());
    let mut scan = vec![[0u8; 4]; w];
    let mut channel = vec![0u8; w];
    for y in 0..h {
        let row = &pixels[y * w..(y + 1) * w];
        for (dst, &rgb) in scan.iter_mut().zip(row) {
            *dst = rgb_to_rgbe(rgb);
        }
        if (8..=32767).contains(&w) {
            out.push(2);
            out.push(2);
            out.push((w >> 8) as u8);
            out.push((w & 0xff) as u8);
            for ch in 0..4 {
                for (dst, px) in channel.iter_mut().zip(&scan) {
                    *dst = px[ch];
                }
                write_rle_channel(&channel, &mut out);
            }
        } else {
            for px in &scan {
                out.extend_from_slice(px);
            }
        }
    }
    Ok(out)
}

fn rgb_to_rgbe(rgb: [f32; 3]) -> [u8; 4] {
    let r = if rgb[0].is_finite() { f64::from(rgb[0]).clamp(0.0, f64::from(MAX_RADIANCE)) } else { 0.0 };
    let g = if rgb[1].is_finite() { f64::from(rgb[1]).clamp(0.0, f64::from(MAX_RADIANCE)) } else { 0.0 };
    let b = if rgb[2].is_finite() { f64::from(rgb[2]).clamp(0.0, f64::from(MAX_RADIANCE)) } else { 0.0 };
    let v = r.max(g).max(b);
    if v < 1e-32 {
        return [0, 0, 0, 0];
    }
    let mut exp = v.log2().floor() as i32 + 1;
    let mut m = v * 2.0f64.powi(-exp);
    if m >= 1.0 {
        exp += 1;
    } else if m < 0.5 {
        exp -= 1;
        m = v * 2.0f64.powi(-exp);
        let _ = m;
    }
    if exp < -127 {
        return [0, 0, 0, 0];
    }
    let exp = exp.min(127);
    let scale = 256.0 * 2.0f64.powi(-exp);
    [
        (r * scale).floor().clamp(0.0, 255.0) as u8,
        (g * scale).floor().clamp(0.0, 255.0) as u8,
        (b * scale).floor().clamp(0.0, 255.0) as u8,
        (exp + 128) as u8,
    ]
}

fn write_rle_channel(data: &[u8], out: &mut Vec<u8>) {
    let n = data.len();
    let mut i = 0;
    while i < n {
        // Measure a repeating run at `i`.
        let mut run = 1;
        while i + run < n && run < 127 && data[i + run] == data[i] {
            run += 1;
        }
        if run >= 4 {
            out.push(128 + run as u8);
            out.push(data[i]);
            i += run;
            continue;
        }
        // Accumulate non-run bytes up to 128, stopping before any run of >= 4.
        let start = i;
        while i < n && i - start < 128 {
            let mut next_run = 1;
            while i + next_run < n && next_run < 4 && data[i + next_run] == data[i] {
                next_run += 1;
            }
            if next_run >= 4 && i > start {
                break;
            }
            i += 1;
        }
        let len = i - start;
        out.push(len as u8);
        out.extend_from_slice(&data[start..i]);
    }
}

/// Area-averaged linear HDR downsample preserving total spherical energy.
fn downsample(src_w: u32, src_h: u32, src: &[[f32; 3]], max_w: u32, max_h: u32) -> (u32, u32, Vec<[f32; 3]>) {
    let scale = (f64::from(max_w) / f64::from(src_w)).min(f64::from(max_h) / f64::from(src_h)).min(1.0);
    let dst_w = ((f64::from(src_w) * scale).round() as u32).clamp(1, max_w);
    let dst_h = ((f64::from(src_h) * scale).round() as u32).clamp(1, max_h);
    let (sw, sh, dw, dh) = (src_w as usize, src_h as usize, dst_w as usize, dst_h as usize);
    let mut out = Vec::with_capacity(dw * dh);
    for dy in 0..dh {
        let y0 = dy * sh / dh;
        let y1 = ((dy + 1) * sh / dh).max(y0 + 1).min(sh);
        for dx in 0..dw {
            let x0 = dx * sw / dw;
            let x1 = ((dx + 1) * sw / dw).max(x0 + 1).min(sw);
            let mut sum = [0.0f64; 3];
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = src[y * sw + x];
                    sum[0] += f64::from(p[0]);
                    sum[1] += f64::from(p[1]);
                    sum[2] += f64::from(p[2]);
                }
            }
            let count = ((x1 - x0) * (y1 - y0)) as f64;
            out.push([
                (sum[0] / count).clamp(0.0, f64::from(MAX_RADIANCE)) as f32,
                (sum[1] / count).clamp(0.0, f64::from(MAX_RADIANCE)) as f32,
                (sum[2] / count).clamp(0.0, f64::from(MAX_RADIANCE)) as f32,
            ]);
        }
    }
    (dst_w, dst_h, out)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Rgbe,
    Xyze,
}

fn decode_raw(bytes: &[u8]) -> Result<(u32, u32, Vec<[f32; 3]>)> {
    if bytes.is_empty() || bytes.len() > MAX_IMPORT_BYTES {
        return Err(Error::Limit("HDR file is empty or exceeds the 64 MiB limit".into()));
    }
    if !bytes.starts_with(b"#?") {
        return Err(Error::InvalidRequest("not a Radiance .hdr file (missing `#?` header)".into()));
    }
    let mut pos = 0usize;
    let header_end = bytes.len().min(MAX_HEADER_BYTES);
    let mut format: Option<Format> = None;
    let mut exposure = 1.0f64;
    let mut color_corr = [1.0f64; 3];
    let mut found_blank = false;
    while pos < header_end {
        let Some(nl) = bytes[pos..header_end].iter().position(|&b| b == b'\n') else {
            return Err(Error::InvalidRequest("unterminated Radiance .hdr header".into()));
        };
        let line_bytes = &bytes[pos..pos + nl];
        pos += nl + 1;
        let line = std::str::from_utf8(line_bytes).unwrap_or("").trim_end_matches('\r');
        if line.is_empty() {
            found_blank = true;
            break;
        }
        if line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("FORMAT=") {
            match rest.trim() {
                "32-bit_rle_rgbe" => format = Some(Format::Rgbe),
                "32-bit_rle_xyze" => format = Some(Format::Xyze),
                other => return Err(Error::InvalidRequest(format!("unsupported HDR format `{other}`"))),
            }
        } else if let Some(rest) = line.strip_prefix("EXPOSURE=") {
            if let Ok(v) = rest.trim().parse::<f64>()
                && v.is_finite()
                && v > 0.0
            {
                exposure *= v;
            }
        } else if let Some(rest) = line.strip_prefix("COLORCORR=") {
            let vals: Vec<f64> = rest.split_whitespace().filter_map(|s| s.parse::<f64>().ok()).collect();
            if vals.len() == 3 && vals.iter().all(|v| v.is_finite() && *v > 0.0) {
                for k in 0..3 {
                    color_corr[k] *= vals[k];
                }
            }
        }
    }
    if !found_blank {
        return Err(Error::InvalidRequest("missing end of Radiance .hdr header".into()));
    }
    let fmt = format.ok_or_else(|| Error::InvalidRequest("missing FORMAT in Radiance .hdr header".into()))?;
    // Resolution string (e.g. `-Y 512 +X 1024`).
    let res_end = bytes.len().min(pos + 256);
    let Some(nl) = bytes[pos..res_end].iter().position(|&b| b == b'\n') else {
        return Err(Error::InvalidRequest("missing resolution line in Radiance .hdr".into()));
    };
    let res_line =
        std::str::from_utf8(&bytes[pos..pos + nl]).map_err(|_| Error::InvalidRequest("invalid resolution line in Radiance .hdr".into()))?.trim();
    pos += nl + 1;
    let (width, height, flip_y, flip_x) = parse_resolution(res_line)?;
    if width == 0 || height == 0 || width > MAX_IMPORT_WIDTH || height > MAX_IMPORT_HEIGHT {
        return Err(Error::Limit(format!("HDR dimensions {width}×{height} exceed {MAX_IMPORT_WIDTH}×{MAX_IMPORT_HEIGHT}")));
    }
    let (w, h) = (width as usize, height as usize);
    let mut pixels = vec![[0.0f32; 3]; w.checked_mul(h).ok_or_else(|| Error::Limit("HDR pixel count overflow".into()))?];
    let mut scan = vec![[0u8; 4]; w];
    let inv = [1.0 / (exposure * color_corr[0]), 1.0 / (exposure * color_corr[1]), 1.0 / (exposure * color_corr[2])];
    let mut data = &bytes[pos..];
    for row in 0..h {
        decode_scanline(&mut data, &mut scan)?;
        let dst_y = if flip_y { h - 1 - row } else { row };
        let dst_row = &mut pixels[dst_y * w..(dst_y + 1) * w];
        for (x, &rgbe) in scan.iter().enumerate() {
            let dst_x = if flip_x { w - 1 - x } else { x };
            dst_row[dst_x] = rgbe_to_rgb(rgbe, inv, fmt);
        }
    }
    Ok((width, height, pixels))
}

fn parse_resolution(line: &str) -> Result<(u32, u32, bool, bool)> {
    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.len() != 4 {
        return Err(Error::InvalidRequest(format!("invalid HDR resolution `{line}`")));
    }
    let flip_y = match parts[0] {
        "-Y" => false,
        "+Y" => true,
        _ => return Err(Error::InvalidRequest(format!("unsupported HDR axis order `{line}`"))),
    };
    let height = parts[1].parse::<u32>().map_err(|_| Error::InvalidRequest(format!("invalid HDR height `{}`", parts[1])))?;
    let flip_x = match parts[2] {
        "+X" => false,
        "-X" => true,
        _ => return Err(Error::InvalidRequest(format!("unsupported HDR axis order `{line}`"))),
    };
    let width = parts[3].parse::<u32>().map_err(|_| Error::InvalidRequest(format!("invalid HDR width `{}`", parts[3])))?;
    Ok((width, height, flip_y, flip_x))
}

fn decode_scanline(data: &mut &[u8], out: &mut [[u8; 4]]) -> Result<()> {
    let w = out.len();
    if data.len() < 4 {
        return Err(Error::InvalidRequest("HDR image ends early inside a scanline".into()));
    }
    let header = [data[0], data[1], data[2], data[3]];
    let is_new_rle = (8..=32767).contains(&w) && header[0] == 2 && header[1] == 2 && (((usize::from(header[2])) << 8) | usize::from(header[3])) == w;
    if is_new_rle {
        *data = &data[4..];
        for ch in 0..4 {
            let mut x = 0usize;
            while x < w {
                let Some((&code, rest)) = data.split_first() else {
                    return Err(Error::InvalidRequest("HDR RLE scanline is truncated".into()));
                };
                *data = rest;
                if code > 128 {
                    let count = usize::from(code - 128);
                    let Some((&val, rest)) = data.split_first() else {
                        return Err(Error::InvalidRequest("HDR RLE run is truncated".into()));
                    };
                    *data = rest;
                    if x + count > w {
                        return Err(Error::InvalidRequest("HDR RLE run overflows scanline width".into()));
                    }
                    for slot in &mut out[x..x + count] {
                        slot[ch] = val;
                    }
                    x += count;
                } else {
                    let count = usize::from(code);
                    if count == 0 || x + count > w || data.len() < count {
                        return Err(Error::InvalidRequest("HDR RLE literal overflows scanline or input".into()));
                    }
                    for (slot, &b) in out[x..x + count].iter_mut().zip(&data[..count]) {
                        slot[ch] = b;
                    }
                    *data = &data[count..];
                    x += count;
                }
            }
        }
        return Ok(());
    }
    // Uncompressed or old-style RLE scanline.
    let mut x = 0usize;
    let mut shift = 0u32;
    while x < w {
        if data.len() < 4 {
            return Err(Error::InvalidRequest("HDR scanline is truncated".into()));
        }
        let px = [data[0], data[1], data[2], data[3]];
        *data = &data[4..];
        if px[0] == 1 && px[1] == 1 && px[2] == 1 {
            if x == 0 || shift >= 24 {
                return Err(Error::InvalidRequest("invalid old-style HDR RLE run".into()));
            }
            let count = usize::from(px[3]) << shift;
            if x + count > w {
                return Err(Error::InvalidRequest("old-style HDR RLE run overflows scanline".into()));
            }
            let prev = out[x - 1];
            for slot in &mut out[x..x + count] {
                *slot = prev;
            }
            x += count;
            shift += 8;
        } else {
            out[x] = px;
            x += 1;
            shift = 0;
        }
    }
    Ok(())
}

fn rgbe_to_rgb(rgbe: [u8; 4], inv_scale: [f64; 3], fmt: Format) -> [f32; 3] {
    if rgbe[3] == 0 {
        return [0.0; 3];
    }
    let f = 2.0f64.powi(i32::from(rgbe[3]) - 136);
    let c0 = (f64::from(rgbe[0]) + 0.5) * f * inv_scale[0];
    let c1 = (f64::from(rgbe[1]) + 0.5) * f * inv_scale[1];
    let c2 = (f64::from(rgbe[2]) + 0.5) * f * inv_scale[2];
    let rgb = match fmt {
        Format::Rgbe => [c0, c1, c2],
        Format::Xyze => [
            3.240_454_2 * c0 - 1.537_138_5 * c1 - 0.498_531_4 * c2,
            -0.969_266_0 * c0 + 1.876_010_8 * c1 + 0.041_556_0 * c2,
            0.055_643_4 * c0 - 0.204_025_9 * c1 + 1.057_225_2 * c2,
        ],
    };
    let cap = f64::from(MAX_RADIANCE);
    [
        if rgb[0].is_finite() { rgb[0].clamp(0.0, cap) as f32 } else { 0.0 },
        if rgb[1].is_finite() { rgb[1].clamp(0.0, cap) as f32 } else { 0.0 },
        if rgb[2].is_finite() { rgb[2].clamp(0.0, cap) as f32 } else { 0.0 },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rle_hdr_round_trips_high_dynamic_range_pixels() -> std::result::Result<(), String> {
        let (w, h) = (32u32, 16u32);
        let mut pixels = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            for x in 0..w {
                let sun = if x == 8 && y == 3 { 40.0 } else { 0.0 };
                let sky = if y < h / 2 { [0.2 + sun, 0.35 + sun * 0.8, 0.7 + sun * 0.4] } else { [0.05, 0.04, 0.03] };
                pixels.push(sky);
            }
        }
        let encoded = encode_hdr(w, h, &pixels).map_err(|e| e.to_string())?;
        let env = decode_hdr_environment(&encoded).map_err(|e| e.to_string())?;
        if (env.width(), env.height()) != (w, h) {
            return Err(format!("size mismatch: {}×{}", env.width(), env.height()));
        }
        for (i, (orig, dec)) in pixels.iter().zip(env.pixels()).enumerate() {
            for k in 0..3 {
                let tol = (orig[k] * 0.02).max(0.005);
                if (orig[k] - dec[k]).abs() > tol {
                    return Err(format!("pixel {i} ch {k}: orig {} vs dec {}", orig[k], dec[k]));
                }
            }
        }
        Ok(())
    }

    #[test]
    fn oversized_hdr_downsamples_to_embed_bounds_preserving_energy() -> std::result::Result<(), String> {
        // A 2048×1024 panorama with uniform sky 2.0 and ground 0.5 downsamples to 1024×512 with the same mean irradiance.
        let (w, h) = (2048u32, 1024u32);
        let mut pixels = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            let rgb = if y < h / 2 { [2.0, 1.5, 1.0] } else { [0.5, 0.5, 0.5] };
            for _ in 0..w {
                pixels.push(rgb);
            }
        }
        let raw = encode_hdr(w, h, &pixels).map_err(|e| e.to_string())?;
        let (env, embedded) = import_hdr_bytes(&raw).map_err(|e| e.to_string())?;
        if env.width() != EMBED_MAX_WIDTH || env.height() != EMBED_MAX_HEIGHT {
            return Err(format!("expected {}×{}, got {}×{}", EMBED_MAX_WIDTH, EMBED_MAX_HEIGHT, env.width(), env.height()));
        }
        let top = env.pixels()[0];
        if (top[0] - 2.0).abs() > 0.05 || (top[1] - 1.5).abs() > 0.05 {
            return Err(format!("sky radiance drifted after downsample: {top:?}"));
        }
        let reloaded = decode_hdr_environment(&embedded).map_err(|e| e.to_string())?;
        if (reloaded.width(), reloaded.height()) != (EMBED_MAX_WIDTH, EMBED_MAX_HEIGHT) {
            return Err("embedded HDR failed to reload at expected dimensions".into());
        }
        Ok(())
    }

    #[test]
    fn corrupt_or_non_hdr_files_are_refused() {
        assert!(decode_hdr_environment(b"").is_err());
        assert!(decode_hdr_environment(b"not an hdr file").is_err());
        assert!(decode_hdr_environment(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 4 +X 8\nshort").is_err());
    }
}
