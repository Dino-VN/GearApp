//! Offline 3D mouse asset compiler for GearApp:
//! Decodes `.glb` (including `EXT_meshopt_compression` + `KHR_mesh_quantization`),
//! decimates to a crisp ~30k-triangle mesh, auto-segments shell/base/wheel/buttons,
//! packs into GearApp's private `.gm3d` format, compresses, encrypts with
//! XChaCha20-Poly1305 (keyed via BLAKE3 KDF + versioned AAD), and signs with Ed25519.
//!
//! Usage:
//!   pack-model --generate-keys
//!   GEARAPP_MODEL_KEY=<64-hex> GEARAPP_MODEL_SIGN_KEY=<64-hex> \
//!     pack-model --input mouse.glb --slug x1-v2 --output assets/models/x1-v2.gm3d.enc [--target-tris 30000]

use std::env;
use std::fs;
use std::io::Write;
use std::path::PathBuf;

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use ed25519_dalek::{Signer, SigningKey};
use flate2::Compression;
use flate2::write::DeflateEncoder;
use rand::RngCore;
use serde::Deserialize;

const GM3D_MAGIC: &[u8; 4] = b"GM3D";
const GM3D_FORMAT_VER: u8 = 1;

#[path = "../../../src/mouse_visuals/parts.rs"]
mod mouse_parts;

#[derive(Deserialize)]
struct GltfRoot {
    #[serde(rename = "bufferViews", default)]
    buffer_views: Vec<GltfBufferView>,
    #[serde(default)]
    accessors: Vec<GltfAccessor>,
    #[serde(default)]
    meshes: Vec<GltfMesh>,
    #[serde(default)]
    nodes: Vec<GltfNode>,
}

#[derive(Deserialize)]
struct GltfBufferView {
    #[serde(rename = "byteOffset", default)]
    byte_offset: usize,
    #[serde(rename = "byteLength")]
    byte_length: usize,
    #[serde(rename = "byteStride")]
    byte_stride: Option<usize>,
    #[serde(default)]
    extensions: Option<GltfBvExtensions>,
}

#[derive(Deserialize)]
struct GltfBvExtensions {
    #[serde(rename = "EXT_meshopt_compression")]
    meshopt: Option<MeshoptCompression>,
}

#[derive(Deserialize)]
struct MeshoptCompression {
    #[serde(rename = "byteOffset", default)]
    byte_offset: usize,
    #[serde(rename = "byteLength")]
    byte_length: usize,
    #[serde(rename = "byteStride")]
    byte_stride: usize,
    count: usize,
    mode: String,
    #[serde(default)]
    filter: Option<String>,
}

#[derive(Deserialize)]
struct GltfAccessor {
    #[serde(rename = "bufferView")]
    buffer_view: usize,
    #[serde(rename = "byteOffset", default)]
    byte_offset: usize,
    #[serde(rename = "componentType")]
    component_type: u32,
    count: usize,
}

#[derive(Deserialize)]
struct GltfMesh {
    primitives: Vec<GltfPrimitive>,
}

#[derive(Deserialize)]
struct GltfPrimitive {
    attributes: std::collections::HashMap<String, usize>,
    indices: Option<usize>,
}

#[derive(Deserialize)]
struct GltfNode {
    mesh: Option<usize>,
    #[serde(default)]
    translation: Option<[f32; 3]>,
    #[serde(default)]
    scale: Option<[f32; 3]>,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PosVertex {
    p: [f32; 3],
}

impl meshopt::DecodePosition for PosVertex {
    fn decode_position(&self) -> [f32; 3] {
        self.p
    }
}

fn parse_glb(bytes: &[u8]) -> Result<(GltfRoot, Vec<u8>), String> {
    if bytes.len() < 20 || &bytes[0..4] != b"glTF" {
        return Err("Not a valid GLB file".into());
    }
    let mut pos = 12usize;
    let mut json_chunk: Option<&[u8]> = None;
    let mut bin_chunk: Option<&[u8]> = None;

    while pos + 8 <= bytes.len() {
        let len = u32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
        let kind = &bytes[pos + 4..pos + 8];
        pos += 8;
        if pos + len > bytes.len() {
            return Err("Truncated GLB chunk".into());
        }
        let slice = &bytes[pos..pos + len];
        pos += len;
        if kind == b"JSON" {
            json_chunk = Some(slice);
        } else if kind == b"BIN\0" {
            bin_chunk = Some(slice);
        }
    }

    let json_bytes = json_chunk.ok_or("Missing JSON chunk")?;
    let bin_bytes = bin_chunk.ok_or("Missing BIN chunk")?.to_vec();
    let root: GltfRoot =
        serde_json::from_slice(json_bytes).map_err(|e| format!("GLTF JSON parse error: {e}"))?;
    Ok((root, bin_bytes))
}

fn decode_buffer_view(bv: &GltfBufferView, bin: &[u8]) -> Result<(Vec<u8>, usize), String> {
    if let Some(mo) = bv.extensions.as_ref().and_then(|e| e.meshopt.as_ref()) {
        let src = bin
            .get(mo.byte_offset..mo.byte_offset + mo.byte_length)
            .ok_or("meshopt slice out of range")?;
        let stride = mo.byte_stride;
        match mo.mode.as_str() {
            "ATTRIBUTES" => {
                let mut out = vec![0u8; mo.count * stride];
                let rc = unsafe {
                    meshopt::ffi::meshopt_decodeVertexBuffer(
                        out.as_mut_ptr() as *mut _,
                        mo.count,
                        stride,
                        src.as_ptr(),
                        src.len(),
                    )
                };
                if rc != 0 {
                    return Err(format!("meshopt_decodeVertexBuffer failed: {rc}"));
                }
                if let Some(filter) = &mo.filter {
                    unsafe {
                        match filter.as_str() {
                            "OCTAHEDRAL" => meshopt::ffi::meshopt_decodeFilterOct(
                                out.as_mut_ptr() as *mut _,
                                mo.count,
                                stride,
                            ),
                            "QUATERNION" => meshopt::ffi::meshopt_decodeFilterQuat(
                                out.as_mut_ptr() as *mut _,
                                mo.count,
                                stride,
                            ),
                            "EXPONENTIAL" => meshopt::ffi::meshopt_decodeFilterExp(
                                out.as_mut_ptr() as *mut _,
                                mo.count,
                                stride,
                            ),
                            _ => {}
                        }
                    }
                }
                Ok((out, stride))
            }
            "TRIANGLES" => {
                let mut out = vec![0u8; mo.count * stride];
                let rc = unsafe {
                    meshopt::ffi::meshopt_decodeIndexBuffer(
                        out.as_mut_ptr() as *mut _,
                        mo.count,
                        stride,
                        src.as_ptr(),
                        src.len(),
                    )
                };
                if rc != 0 {
                    return Err(format!("meshopt_decodeIndexBuffer failed: {rc}"));
                }
                Ok((out, stride))
            }
            other => Err(format!("Unsupported meshopt mode: {other}")),
        }
    } else {
        let src = bin
            .get(bv.byte_offset..bv.byte_offset + bv.byte_length)
            .ok_or("bufferView out of range")?;
        Ok((src.to_vec(), bv.byte_stride.unwrap_or(0)))
    }
}

struct Mesh {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    indices: Vec<u32>,
}

fn load_glb_mesh(path: &PathBuf) -> Result<Mesh, String> {
    let raw = fs::read(path).map_err(|e| format!("Failed reading {}: {e}", path.display()))?;
    let (root, bin) = parse_glb(&raw)?;
    let mesh = root.meshes.first().ok_or("No mesh in GLB")?;
    let prim = mesh.primitives.first().ok_or("No primitive in GLB")?;

    let pos_acc_idx = *prim
        .attributes
        .get("POSITION")
        .ok_or("Missing POSITION attribute")?;
    let pos_acc = &root.accessors[pos_acc_idx];
    let pos_bv = &root.buffer_views[pos_acc.buffer_view];
    let (pos_bytes, pos_stride) = decode_buffer_view(pos_bv, &bin)?;

    let (scale, trans) = root
        .nodes
        .iter()
        .find(|n| n.mesh == Some(0))
        .map(|n| {
            (
                n.scale.unwrap_or([1.0; 3]),
                n.translation.unwrap_or([0.0; 3]),
            )
        })
        .unwrap_or(([1.0; 3], [0.0; 3]));

    let mut positions = Vec::with_capacity(pos_acc.count);
    match pos_acc.component_type {
        5126 => {
            // f32
            let stride = if pos_stride > 0 { pos_stride } else { 12 };
            for i in 0..pos_acc.count {
                let off = pos_acc.byte_offset + i * stride;
                let x = f32::from_le_bytes(pos_bytes[off..off + 4].try_into().unwrap());
                let y = f32::from_le_bytes(pos_bytes[off + 4..off + 8].try_into().unwrap());
                let z = f32::from_le_bytes(pos_bytes[off + 8..off + 12].try_into().unwrap());
                positions.push([
                    x * scale[0] + trans[0],
                    y * scale[1] + trans[1],
                    z * scale[2] + trans[2],
                ]);
            }
        }
        5123 => {
            // u16 quantized
            let stride = if pos_stride > 0 { pos_stride } else { 6 };
            for i in 0..pos_acc.count {
                let off = pos_acc.byte_offset + i * stride;
                let x = u16::from_le_bytes(pos_bytes[off..off + 2].try_into().unwrap()) as f32;
                let y = u16::from_le_bytes(pos_bytes[off + 2..off + 4].try_into().unwrap()) as f32;
                let z = u16::from_le_bytes(pos_bytes[off + 4..off + 6].try_into().unwrap()) as f32;
                positions.push([
                    x * scale[0] + trans[0],
                    y * scale[1] + trans[1],
                    z * scale[2] + trans[2],
                ]);
            }
        }
        5122 => {
            // i16 quantized
            let stride = if pos_stride > 0 { pos_stride } else { 6 };
            for i in 0..pos_acc.count {
                let off = pos_acc.byte_offset + i * stride;
                let x = i16::from_le_bytes(pos_bytes[off..off + 2].try_into().unwrap()) as f32;
                let y = i16::from_le_bytes(pos_bytes[off + 2..off + 4].try_into().unwrap()) as f32;
                let z = i16::from_le_bytes(pos_bytes[off + 4..off + 6].try_into().unwrap()) as f32;
                positions.push([
                    x * scale[0] + trans[0],
                    y * scale[1] + trans[1],
                    z * scale[2] + trans[2],
                ]);
            }
        }
        other => return Err(format!("Unsupported POSITION componentType: {other}")),
    }

    let idx_acc_idx = prim.indices.ok_or("Mesh has no index buffer")?;
    let idx_acc = &root.accessors[idx_acc_idx];
    let idx_bv = &root.buffer_views[idx_acc.buffer_view];
    let (idx_bytes, _) = decode_buffer_view(idx_bv, &bin)?;

    let mut indices = Vec::with_capacity(idx_acc.count);
    match idx_acc.component_type {
        5125 => {
            for i in 0..idx_acc.count {
                let off = idx_acc.byte_offset + i * 4;
                indices.push(u32::from_le_bytes(
                    idx_bytes[off..off + 4].try_into().unwrap(),
                ));
            }
        }
        5123 => {
            for i in 0..idx_acc.count {
                let off = idx_acc.byte_offset + i * 2;
                indices
                    .push(u16::from_le_bytes(idx_bytes[off..off + 2].try_into().unwrap()) as u32);
            }
        }
        other => return Err(format!("Unsupported index componentType: {other}")),
    }

    // The X1 source stores signed octahedral normals. decode_buffer_view already
    // unfolded them. Preserve these split normals through simplification.
    let mut normals = Vec::new();
    if let Some(&index) = prim.attributes.get("NORMAL") {
        let acc = &root.accessors[index];
        if acc.count == positions.len() && matches!(acc.component_type, 5120 | 5126) {
            let (bytes, stride) = decode_buffer_view(&root.buffer_views[acc.buffer_view], &bin)?;
            let width = if acc.component_type == 5120 { 1 } else { 4 };
            for i in 0..acc.count {
                let start = acc.byte_offset + i * stride.max(3 * width);
                let mut n = [0.0; 3];
                for k in 0..3 {
                    let off = start + k * width;
                    let v = if width == 1 {
                        bytes[off] as i8 as f32 / 127.0
                    } else {
                        f32::from_le_bytes(bytes[off..off + 4].try_into().unwrap())
                    };
                    n[k] = v / scale[k];
                }
                let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-8);
                normals.push(n.map(|v| v / len));
            }
        }
    }
    if normals.is_empty() {
        normals = compute_smooth_normals(&positions, &indices);
    }
    Ok(Mesh {
        positions,
        normals,
        indices,
    })
}

fn compute_bounds(positions: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let mut mn = [f32::INFINITY; 3];
    let mut mx = [f32::NEG_INFINITY; 3];
    for p in positions {
        for k in 0..3 {
            mn[k] = mn[k].min(p[k]);
            mx[k] = mx[k].max(p[k]);
        }
    }
    (mn, mx)
}

/// Ensure canonical mouse orientation (right-handed):
/// - Centered at origin `(0, 0, 0)`
/// - `Y`: up (`-Y` = bottom base, `+Y` = top hump)
/// - `Z`: front nose = `+Z`, rear palm = `-Z`
/// - `X`: mouse's LEFT flank (thumb buttons & LMB) = `+X`, RIGHT flank (RMB) = `-X`
fn canonicalize_orientation(
    shape: mouse_parts::Shape,
    positions: &mut [[f32; 3]],
    normals: &mut [[f32; 3]],
) {
    let (mn, mx) = compute_bounds(positions);
    let cx = (mn[0] + mx[0]) * 0.5;
    let cy = (mn[1] + mx[1]) * 0.5;
    let cz = (mn[2] + mx[2]) * 0.5;
    for p in positions.iter_mut() {
        p[0] -= cx;
        p[1] -= cy;
        p[2] -= cz;
    }

    // The highest point is on the rear palm rest for all supported shapes.
    // On G502 X, the tall spine sits near z=0 so compare the rear palm band
    // against the lower front nose band to decide whether a 180° Y rotation is needed.
    let needs_rotate = if matches!(
        shape,
        mouse_parts::Shape::G502X | mouse_parts::Shape::G502Hero
    ) {
        // On G502, the front nose tip (|z| > 45) sits lower than the rear palm tail.
        let pos_z_end = positions
            .iter()
            .filter(|p| p[2] > 45.0)
            .map(|p| p[1])
            .fold(f32::NEG_INFINITY, f32::max);
        let neg_z_end = positions
            .iter()
            .filter(|p| p[2] < -45.0)
            .map(|p| p[1])
            .fold(f32::NEG_INFINITY, f32::max);
        pos_z_end > neg_z_end
    } else {
        let peak = positions
            .iter()
            .max_by(|a, b| a[1].total_cmp(&b[1]))
            .expect("empty GLB");
        peak[2] > 0.0
    };
    if needs_rotate {
        eprintln!("Rotating 180° around Y so front nose points toward +Z");
        for p in positions.iter_mut().chain(normals) {
            p[0] = -p[0];
            p[2] = -p[2];
        }
    }
}

fn compute_smooth_normals(positions: &[[f32; 3]], indices: &[u32]) -> Vec<[f32; 3]> {
    let mut accum = vec![[0.0f32; 3]; positions.len()];
    for tri in indices.chunks_exact(3) {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        let a = positions[i0];
        let b = positions[i1];
        let c = positions[i2];
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [
            ab[1] * ac[2] - ab[2] * ac[1],
            ab[2] * ac[0] - ab[0] * ac[2],
            ab[0] * ac[1] - ab[1] * ac[0],
        ];
        for idx in [i0, i1, i2] {
            accum[idx][0] += n[0];
            accum[idx][1] += n[1];
            accum[idx][2] += n[2];
        }
    }
    for n in &mut accum {
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if len > 1e-8 {
            n[0] /= len;
            n[1] /= len;
            n[2] /= len;
        } else {
            *n = [0.0, 1.0, 0.0];
        }
    }
    accum
}

/// Smooth broad reflections using neighbours in the full-resolution scan.
/// Fitting the local slope compensates for the very uneven density of samples
/// near edges. Reject points across folds or on the other side of a thin wall.
fn filter_normals(
    shape: mouse_parts::Shape,
    vertices: &[([f32; 3], [f32; 3])],
    positions: &[[f32; 3]],
    normals: &mut [[f32; 3]],
) {
    use std::collections::HashMap;
    let (min, max) = compute_bounds(positions);
    let scale = mouse_parts::reference_scale(min, max);
    let reference = |p| mouse_parts::reference_point(p, scale);
    let cell = |p: [f32; 3]| p.map(|v| (v / 4.0).floor() as i32);
    let mut grid = HashMap::<_, Vec<_>>::new();
    for &(p, n) in vertices {
        let p = reference(p);
        grid.entry(cell(p)).or_default().push((p, n));
    }
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    for (&p, n) in positions.iter().zip(normals) {
        let p = reference(p);
        if shape.surface(p, *n).0 == mouse_parts::PART_SCROLL_WHEEL {
            continue;
        }
        let [x, y, z] = cell(p);
        let mut sum = [0.0; 3];
        let mut weight = 0.0;
        // Drop the dominant normal axis to obtain two surface coordinates.
        let axis = (0..3)
            .max_by(|&a, &b| n[a].abs().total_cmp(&n[b].abs()))
            .unwrap();
        let (mut u, mut v, mut uu, mut vv, mut uv) = (0.0, 0.0, 0.0, 0.0, 0.0);
        let (mut un, mut vn) = ([0.0; 3], [0.0; 3]);
        for i in x - 1..=x + 1 {
            for j in y - 1..=y + 1 {
                for k in z - 1..=z + 1 {
                    let Some(neighbours) = grid.get(&[i, j, k]) else {
                        continue;
                    };
                    for &(q, m) in neighbours {
                        let d = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
                        let r2 = dot(d, d);
                        if r2 >= 16.0 || dot(d, *n).abs() > 0.45 || dot(m, *n) < 0.978 {
                            continue;
                        }
                        let w = (1.0 - r2 / 16.0).powi(2);
                        let (a, b) = (d[(axis + 1) % 3], d[(axis + 2) % 3]);
                        weight += w;
                        u += w * a;
                        v += w * b;
                        uu += w * a * a;
                        vv += w * b * b;
                        uv += w * a * b;
                        for l in 0..3 {
                            sum[l] += w * m[l];
                            un[l] += w * a * m[l];
                            vn[l] += w * b * m[l];
                        }
                    }
                }
            }
        }
        // Intercept of the weighted least-squares plane for each component.
        let det = uu * vv - uv * uv;
        let a = u * vv - v * uv;
        let b = v * uu - u * uv;
        if weight * det - a * u - b * v > 1e-4 {
            let fitted = std::array::from_fn(|i| sum[i] * det - un[i] * a - vn[i] * b);
            let len = dot(fitted, fitted).sqrt();
            if dot(fitted, *n) > 0.99 * len {
                *n = fitted.map(|v| v / len);
            }
        }
    }
}

/// Octahedral encode unit normal to 2 signed bytes (`[-127..127]`).
fn encode_oct_normal(n: [f32; 3]) -> [i8; 2] {
    let l1 = n[0].abs() + n[1].abs() + n[2].abs();
    let (mut x, mut y, z) = if l1 > 1e-8 {
        (n[0] / l1, n[1] / l1, n[2] / l1)
    } else {
        (0.0, 1.0, 0.0)
    };
    if z < 0.0 {
        let ox = (1.0 - y.abs()) * if x >= 0.0 { 1.0 } else { -1.0 };
        let oy = (1.0 - x.abs()) * if y >= 0.0 { 1.0 } else { -1.0 };
        x = ox;
        y = oy;
    }
    [
        (x * 127.0).round().clamp(-127.0, 127.0) as i8,
        (y * 127.0).round().clamp(-127.0, 127.0) as i8,
    ]
}

fn write_varint(out: &mut Vec<u8>, mut v: u32) {
    while v >= 0x80 {
        out.push(((v as u8) & 0x7F) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn zigzag(v: i32) -> u32 {
    ((v << 1) ^ (v >> 31)) as u32
}

fn derive_model_key(master_key: &[u8; 32], key_id: u8, slug: &str) -> [u8; 32] {
    let mut input = Vec::with_capacity(33 + slug.len());
    input.extend_from_slice(master_key);
    input.push(key_id);
    input.extend_from_slice(slug.as_bytes());
    blake3::derive_key("GearApp GM3D v1", &input)
}

fn build_aad(key_id: u8, slug: &str) -> Vec<u8> {
    let mut aad = Vec::with_capacity(16 + slug.len());
    aad.extend_from_slice(b"GM3D:v1:");
    aad.push(key_id);
    aad.push(b':');
    aad.extend_from_slice(slug.as_bytes());
    aad
}

fn pack_gm3d_plaintext(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    parts: &[u8],
    indices: &[u32],
    mn: [f32; 3],
    mx: [f32; 3],
) -> Vec<u8> {
    let vcount = positions.len() as u32;
    let tcount = (indices.len() / 3) as u32;
    let mut buf = Vec::with_capacity(32 + positions.len() * 9 + indices.len() * 2);

    buf.extend_from_slice(&vcount.to_le_bytes());
    buf.extend_from_slice(&tcount.to_le_bytes());
    for v in mn {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    for v in mx {
        buf.extend_from_slice(&v.to_le_bytes());
    }

    let span = [
        (mx[0] - mn[0]).max(1e-5),
        (mx[1] - mn[1]).max(1e-5),
        (mx[2] - mn[2]).max(1e-5),
    ];

    for i in 0..positions.len() {
        let p = positions[i];
        let qx = (((p[0] - mn[0]) / span[0]) * 65534.0 - 32767.0)
            .round()
            .clamp(-32767.0, 32767.0) as i16;
        let qy = (((p[1] - mn[1]) / span[1]) * 65534.0 - 32767.0)
            .round()
            .clamp(-32767.0, 32767.0) as i16;
        let qz = (((p[2] - mn[2]) / span[2]) * 65534.0 - 32767.0)
            .round()
            .clamp(-32767.0, 32767.0) as i16;
        buf.extend_from_slice(&qx.to_le_bytes());
        buf.extend_from_slice(&qy.to_le_bytes());
        buf.extend_from_slice(&qz.to_le_bytes());
        let oct = encode_oct_normal(normals[i]);
        buf.push(oct[0] as u8);
        buf.push(oct[1] as u8);
        buf.push(parts[i]);
    }

    // Delta-zigzag varint encoded triangle indices
    let mut prev: i32 = 0;
    for &idx in indices {
        let cur = idx as i32;
        write_varint(&mut buf, zigzag(cur - prev));
        prev = cur;
    }

    let mut enc = DeflateEncoder::new(Vec::new(), Compression::best());
    enc.write_all(&buf).expect("deflate write");
    enc.finish().expect("deflate finish")
}

fn parse_hex32(s: &str, name: &str) -> Result<[u8; 32], String> {
    let raw = hex::decode(s.trim()).map_err(|e| format!("{name} invalid hex: {e}"))?;
    raw.try_into()
        .map_err(|_| format!("{name} must be 32 bytes (64 hex chars)"))
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.iter().any(|a| a == "--generate-keys") {
        let mut master = [0u8; 32];
        let mut sign_seed = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut master);
        rand::thread_rng().fill_bytes(&mut sign_seed);
        let signing = SigningKey::from_bytes(&sign_seed);
        let verify = signing.verifying_key();
        println!("GEARAPP_MODEL_KEY={}", hex::encode(master));
        println!("GEARAPP_MODEL_SIGN_KEY={}", hex::encode(sign_seed));
        println!("GEARAPP_MODEL_PUBKEY={}", hex::encode(verify.to_bytes()));
        return;
    }

    let mut input: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut slug: Option<String> = None;
    let mut target_tris: usize = 30_000;
    let mut key_id: u8 = 1;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--input" => {
                i += 1;
                input = args.get(i).map(PathBuf::from);
            }
            "--output" => {
                i += 1;
                output = args.get(i).map(PathBuf::from);
            }
            "--slug" => {
                i += 1;
                slug = args.get(i).cloned();
            }
            "--target-tris" => {
                i += 1;
                if let Some(v) = args.get(i).and_then(|s| s.parse().ok()) {
                    target_tris = v;
                }
            }
            "--key-id" => {
                i += 1;
                if let Some(v) = args.get(i).and_then(|s| s.parse().ok()) {
                    key_id = v;
                }
            }
            _ => {}
        }
        i += 1;
    }

    let input = input.expect("Missing --input <file.glb>");
    let output = output.expect("Missing --output <file.gm3d.enc>");
    let slug = slug.expect("Missing --slug <model-slug>");

    let master_hex = env::var("GEARAPP_MODEL_KEY").expect("Missing GEARAPP_MODEL_KEY env var");
    let sign_hex =
        env::var("GEARAPP_MODEL_SIGN_KEY").expect("Missing GEARAPP_MODEL_SIGN_KEY env var");
    let master_key = parse_hex32(&master_hex, "GEARAPP_MODEL_KEY").unwrap();
    let sign_seed = parse_hex32(&sign_hex, "GEARAPP_MODEL_SIGN_KEY").unwrap();
    let signing_key = SigningKey::from_bytes(&sign_seed);

    let Mesh {
        mut positions,
        mut normals,
        mut indices,
    } = load_glb_mesh(&input).expect("Failed loading GLB");
    eprintln!(
        "Loaded raw mesh: {} verts, {} tris",
        positions.len(),
        indices.len() / 3
    );

    let shape = mouse_parts::Shape::from_slug(&slug).expect("missing shape profile");
    if matches!(
        shape,
        mouse_parts::Shape::R1 | mouse_parts::Shape::G502X | mouse_parts::Shape::G502Hero
    ) {
        // These GLB scans store per-face corner normals with over a million
        // disconnected vertices. Weld identical positions before simplification.
        let (count, remap) = meshopt::generate_vertex_remap(&positions, Some(&indices));
        positions = meshopt::remap_vertex_buffer(&positions, count, &remap);
        indices = meshopt::remap_index_buffer(Some(&indices), count, &remap);
        normals = compute_smooth_normals(&positions, &indices);
        eprintln!(
            "Welded mesh: {} verts, {} tris",
            positions.len(),
            indices.len() / 3
        );
    }
    canonicalize_orientation(shape, &mut positions, &mut normals);

    // Decimate with meshopt::simplify to target triangle budget while keeping clean silhouettes.
    let target_index_count = (target_tris * 3).min(indices.len());
    let pos_verts: Vec<PosVertex> = positions.iter().map(|&p| PosVertex { p }).collect();
    let adapter = meshopt::VertexDataAdapter::new(
        meshopt::typed_to_bytes(&pos_verts),
        std::mem::size_of::<PosVertex>(),
        0,
    )
    .expect("vertex adapter");
    // Include changes in normal direction in the collapse cost. A modest
    // weight protects the wheel ribs and paddle lips without spending the
    // triangle budget on quantization noise in the broad satin surfaces.
    let mut simp_indices = meshopt::simplify_with_attributes_and_locks(
        &indices,
        &adapter,
        normals.as_flattened(),
        &[0.012; 3],
        std::mem::size_of::<[f32; 3]>(),
        &vec![false; positions.len()],
        target_index_count,
        0.02,
        meshopt::SimplifyOptions::None,
        None,
    );

    // Compact by source index, never by position alone. Coincident vertices
    // at hard edges carry distinct normals. Fetch order also shrinks index deltas.
    meshopt::optimize_vertex_cache_in_place(&mut simp_indices, positions.len());
    let vertices: Vec<_> = positions.into_iter().zip(normals).collect();
    let (final_positions, mut normals): (Vec<_>, Vec<_>) =
        meshopt::optimize_vertex_fetch(&mut simp_indices, &vertices)
            .into_iter()
            .unzip();
    assert!(
        final_positions.len() <= 65_535 && simp_indices.len() <= 3 * 120_000,
        "mesh exceeds the GM3D runtime limits"
    );
    filter_normals(shape, &vertices, &final_positions, &mut normals);
    let (mn, mx) = compute_bounds(&final_positions);
    let scale = mouse_parts::reference_scale(mn, mx);
    let parts: Vec<u8> = final_positions
        .iter()
        .zip(&normals)
        .map(|(&p, &n)| shape.surface(mouse_parts::reference_point(p, scale), n).0)
        .collect();

    let mut part_counts = [0usize; mouse_parts::PART_COUNT];
    for &pt in &parts {
        part_counts[pt as usize] += 1;
    }
    eprintln!(
        "Simplified mesh: {} verts, {} tris | parts: base={} top={} wheel={} lmb={} rmb={} fwd={} back={} sniper={} dpi-={} dpi+={} prof={}",
        final_positions.len(),
        simp_indices.len() / 3,
        part_counts[0],
        part_counts[1],
        part_counts[2],
        part_counts[3],
        part_counts[4],
        part_counts[5],
        part_counts[6],
        part_counts[7],
        part_counts[8],
        part_counts[9],
        part_counts[10],
    );

    let compressed = pack_gm3d_plaintext(&final_positions, &normals, &parts, &simp_indices, mn, mx);
    eprintln!("Compressed .gm3d payload: {} bytes", compressed.len());

    // Encrypt with XChaCha20-Poly1305 using keyed BLAKE3 derivation + versioned AAD.
    let model_key = derive_model_key(&master_key, key_id, &slug);
    let cipher = XChaCha20Poly1305::new((&model_key).into());
    let mut nonce_bytes = [0u8; 24];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let aad = build_aad(key_id, &slug);
    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce_bytes),
            Payload {
                msg: &compressed,
                aad: &aad,
            },
        )
        .expect("AEAD encrypt");

    // Sign header + nonce + slug + ciphertext with Ed25519.
    let mut sign_msg = Vec::with_capacity(6 + 24 + slug.len() + ciphertext.len());
    sign_msg.extend_from_slice(GM3D_MAGIC);
    sign_msg.push(GM3D_FORMAT_VER);
    sign_msg.push(key_id);
    sign_msg.extend_from_slice(&nonce_bytes);
    sign_msg.extend_from_slice(slug.as_bytes());
    sign_msg.extend_from_slice(&ciphertext);
    let sig = signing_key.sign(&sign_msg);

    // Final `.gm3d.enc` envelope:
    //   [4B magic][1B ver][1B key_id][24B nonce][64B Ed25519 sig][ciphertext]
    let mut envelope = Vec::with_capacity(94 + ciphertext.len());
    envelope.extend_from_slice(GM3D_MAGIC);
    envelope.push(GM3D_FORMAT_VER);
    envelope.push(key_id);
    envelope.extend_from_slice(&nonce_bytes);
    envelope.extend_from_slice(&sig.to_bytes());
    envelope.extend_from_slice(&ciphertext);

    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent).expect("create output parent dir");
    }
    fs::write(&output, &envelope).expect("write encrypted model");
    println!("Wrote {} ({} bytes)", output.display(), envelope.len());
}
