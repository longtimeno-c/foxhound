// victory.exe exports `D3D12SDKVersion` and `D3D12SDKPath` (src/agility.rs):
// Direct3D 12 reads them from the process's executable to load Microsoft's
// newer runtime from `D3D12\` beside it (Windows 10). An executable exports
// nothing by itself, so the linker is told to. `d3d12.dll` is delay-loaded:
// imported the usual way it loads before `main`, and would read the version
// before `agility::match_d3d12_core` has set it (Windows 11 without the
// folder would then be asked for a runtime it does not have).
//
// It also carries the Foxhound mark as its icon (icon group 1, which the
// game window's class loads): drawn here, written as a compiled resource file
// (.res) into OUT_DIR and handed to the linker, which takes .res files as
// input. No image is kept in the repository and no resource compiler is
// needed.
fn main() {
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/EXPORT:D3D12SDKVersion,DATA");
        println!("cargo:rustc-link-arg-bins=/EXPORT:D3D12SDKPath,DATA");
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:d3d12.dll");
        println!("cargo:rustc-link-arg-bins=delayimp.lib");
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
        let res = out.join("foxhound-icon.res");
        std::fs::write(&res, mark::res()).expect("writing the icon resource");
        println!("cargo:rustc-link-arg-bins={}", res.display());
    }
    println!("cargo:rerun-if-changed=build.rs");
}

/// The Foxhound mark, as launcher/Mark.cs draws it for Foxhound.exe: the same
/// shapes, sizes and sampling, so both programs show the same icon. Change
/// both together.
mod mark {
    const SIZES: [u32; 6] = [16, 24, 32, 48, 64, 256];

    const BACK: [u8; 3] = [24, 26, 31]; // the launcher's Theme.Back
    const FUR: [u8; 3] = [232, 142, 48]; // Theme.Accent
    const FACE: [u8; 3] = [244, 236, 224];
    const DARK: [u8; 3] = [24, 26, 31];

    type Rgb = [u8; 3];
    type Shape = (Rgb, Vec<(f32, f32)>);

    /// Each shape's colour and corners (x, y in a unit square, y downwards),
    /// drawn in order; a sample takes the colour of the last shape holding it.
    fn shapes() -> Vec<Shape> {
        let mut all = vec![(BACK, rounded_square(0.22, 8))];
        let fixed: [(Rgb, &[(f32, f32)]); 7] = [
            (
                FUR,
                &[
                    (0.14, 0.10),
                    (0.40, 0.32),
                    (0.60, 0.32),
                    (0.86, 0.10),
                    (0.88, 0.54),
                    (0.50, 0.90),
                    (0.12, 0.54),
                ],
            ),
            (DARK, &[(0.20, 0.21), (0.34, 0.33), (0.21, 0.40)]),
            (DARK, &[(0.80, 0.21), (0.66, 0.33), (0.79, 0.40)]),
            (
                FACE,
                &[
                    (0.12, 0.54),
                    (0.40, 0.60),
                    (0.50, 0.70),
                    (0.60, 0.60),
                    (0.88, 0.54),
                    (0.50, 0.90),
                ],
            ),
            (
                DARK,
                &[(0.27, 0.43), (0.43, 0.48), (0.41, 0.54), (0.29, 0.50)],
            ),
            (
                DARK,
                &[(0.73, 0.43), (0.57, 0.48), (0.59, 0.54), (0.71, 0.50)],
            ),
            (DARK, &[(0.42, 0.79), (0.58, 0.79), (0.50, 0.90)]),
        ];
        all.extend(fixed.iter().map(|(c, p)| (*c, p.to_vec())));
        all
    }

    /// The unit square with corners of radius `r`, each as `steps` pieces.
    fn rounded_square(r: f32, steps: u32) -> Vec<(f32, f32)> {
        let centres = [(1.0 - r, r), (r, r), (r, 1.0 - r), (1.0 - r, 1.0 - r)];
        let mut p = Vec::new();
        for (c, (cx, cy)) in centres.iter().enumerate() {
            for s in 0..=steps {
                let a = (c as f64 * 90.0 + s as f64 * 90.0 / steps as f64).to_radians();
                p.push((
                    cx + (r as f64 * a.cos()) as f32,
                    cy - (r as f64 * a.sin()) as f32,
                ));
            }
        }
        p
    }

    fn inside(p: &[(f32, f32)], x: f32, y: f32) -> bool {
        let mut inside = false;
        let mut j = p.len() - 1;
        for i in 0..p.len() {
            let ((xi, yi), (xj, yj)) = (p[i], p[j]);
            if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
                inside = !inside;
            }
            j = i;
        }
        inside
    }

    /// One size: rows top-down, blue, green, red, alpha.
    fn pixels(shapes: &[Shape], size: u32) -> Vec<u8> {
        let grid: u32 = if size >= 64 { 4 } else { 8 };
        let mut px = vec![0u8; (size * size * 4) as usize];
        for y in 0..size {
            for x in 0..size {
                let (mut sum, mut covered) = ([0u32; 3], 0u32);
                for sy in 0..grid {
                    for sx in 0..grid {
                        let ux = (x as f32 + (sx as f32 + 0.5) / grid as f32) / size as f32;
                        let uy = (y as f32 + (sy as f32 + 0.5) / grid as f32) / size as f32;
                        if let Some((c, _)) = shapes.iter().rev().find(|(_, p)| inside(p, ux, uy)) {
                            for k in 0..3 {
                                sum[k] += u32::from(c[k]);
                            }
                            covered += 1;
                        }
                    }
                }
                if covered == 0 {
                    continue;
                }
                let at = ((y * size + x) * 4) as usize;
                let avg = |v: u32| ((v + covered / 2) / covered) as u8;
                px[at] = avg(sum[2]);
                px[at + 1] = avg(sum[1]);
                px[at + 2] = avg(sum[0]);
                px[at + 3] = ((covered * 255 + grid * grid / 2) / (grid * grid)) as u8;
            }
        }
        px
    }

    /// An icon image as a 32-bit bitmap with an all-clear AND mask.
    fn dib(shapes: &[Shape], size: u32) -> Vec<u8> {
        let px = pixels(shapes, size);
        let mask_row = size.div_ceil(32) * 4;
        let mut d = Vec::new();
        for v in [40, size, size * 2] {
            d.extend_from_slice(&v.to_le_bytes()); // BITMAPINFOHEADER; the height counts the mask
        }
        d.extend_from_slice(&1u16.to_le_bytes());
        d.extend_from_slice(&32u16.to_le_bytes());
        for v in [0, size * size * 4 + mask_row * size, 0, 0, 0, 0] {
            d.extend_from_slice(&v.to_le_bytes());
        }
        let row = (size * 4) as usize;
        for y in (0..size as usize).rev() {
            d.extend_from_slice(&px[y * row..(y + 1) * row]);
        }
        d.resize(d.len() + (mask_row * size) as usize, 0);
        d
    }

    /// One entry of a .res file: its header (numeric type and name) and data,
    /// padded to four bytes.
    fn entry(res: &mut Vec<u8>, kind: u16, name: u16, flags: u16, data: &[u8]) {
        res.extend_from_slice(&(data.len() as u32).to_le_bytes());
        res.extend_from_slice(&32u32.to_le_bytes());
        for v in [0xFFFF, kind, 0xFFFF, name] {
            res.extend_from_slice(&v.to_le_bytes());
        }
        res.extend_from_slice(&0u32.to_le_bytes()); // data version
        res.extend_from_slice(&flags.to_le_bytes());
        res.extend_from_slice(&0u16.to_le_bytes()); // language neutral
        res.extend_from_slice(&[0; 8]); // version, characteristics
        res.extend_from_slice(data);
        res.resize(res.len().next_multiple_of(4), 0);
    }

    /// A compiled resource file holding one image per size (RT_ICON 1..) and
    /// the group that lists them (RT_GROUP_ICON 1).
    pub fn res() -> Vec<u8> {
        const RT_ICON: u16 = 3;
        const RT_GROUP_ICON: u16 = 14;
        let shapes = shapes();
        let mut res = Vec::new();
        entry(&mut res, 0, 0, 0, &[]); // the empty first entry that marks a 32-bit .res
        let mut group = Vec::new();
        for v in [0u16, 1, SIZES.len() as u16] {
            group.extend_from_slice(&v.to_le_bytes());
        }
        for (n, &size) in SIZES.iter().enumerate() {
            let image = dib(&shapes, size);
            let id = n as u16 + 1;
            entry(&mut res, RT_ICON, id, 0x1010, &image);
            group.extend_from_slice(&[(size & 0xFF) as u8, (size & 0xFF) as u8, 0, 0]); // (256 is written as 0)
            group.extend_from_slice(&1u16.to_le_bytes());
            group.extend_from_slice(&32u16.to_le_bytes());
            group.extend_from_slice(&(image.len() as u32).to_le_bytes());
            group.extend_from_slice(&id.to_le_bytes());
        }
        entry(&mut res, RT_GROUP_ICON, 1, 0x1030, &group);
        res
    }
}
