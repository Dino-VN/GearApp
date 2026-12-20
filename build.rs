use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// Public Ed25519 verification key for signed `.gm3d.enc` assets (safe to embed;
/// the private signing key and symmetric encryption key are never committed).
const DEFAULT_VERIFY_PUBKEY_HEX: &str =
    "7b4baed1fa38fb9b5d584413c4946c6a96fdb97d401509bd02841cd3b8ed7aae";

fn decode_hex_32(raw: &str) -> Option<[u8; 32]> {
    let s = raw.trim();
    if s.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for i in 0..32 {
        out[i] = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

fn read_key_from_local_env_file(var_name: &str) -> Option<String> {
    let text = fs::read_to_string(".gearapp-keys.env").ok()?;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(var_name)
            && let Some(val) = rest.strip_prefix('=')
        {
            let v = val.trim().trim_matches('"').trim_matches('\'');
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

fn resolve_hex_32(var_name: &str) -> Option<[u8; 32]> {
    if let Ok(v) = env::var(var_name)
        && let Some(bytes) = decode_hex_32(&v)
    {
        return Some(bytes);
    }
    read_key_from_local_env_file(var_name).and_then(|v| decode_hex_32(&v))
}

fn next_u64(state: &mut u64) -> u64 {
    // SplitMix64 PRNG for per-build randomized key share masking.
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn generate_model_vault() {
    println!("cargo:rerun-if-env-changed=GEARAPP_MODEL_KEY");
    println!("cargo:rerun-if-env-changed=GEARAPP_MODEL_PUBKEY");
    println!("cargo:rerun-if-changed=.gearapp-keys.env");

    let pubkey = resolve_hex_32("GEARAPP_MODEL_PUBKEY")
        .or_else(|| decode_hex_32(DEFAULT_VERIFY_PUBKEY_HEX))
        .expect("invalid Ed25519 verify pubkey");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let dest = out_dir.join("model_vault.rs");

    let mut code = String::new();
    code.push_str(&format!(
        "pub(crate) const VERIFY_PUB: [u8; 32] = {:?};\n",
        pubkey
    ));

    if let Some(master) = resolve_hex_32("GEARAPP_MODEL_KEY") {
        // Seed per-build obfuscation shares so no static 32-byte key appears in .rodata.
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0xA5A5_5A5A);
        let mut rng = nanos ^ (std::process::id() as u64).rotate_left(17) ^ 0xD1B5_4A32_D192_ED03;

        let mut share_a = [0u8; 32];
        let mut share_b = [0u8; 32];
        let mut share_c = [0u8; 32];
        let mut rots = [0u32; 32];
        let mut adds = [0u8; 32];

        // Shuffled permutation of 0..32
        let mut perm: [usize; 32] = core::array::from_fn(|i| i);
        for i in (1..32).rev() {
            let j = (next_u64(&mut rng) as usize) % (i + 1);
            perm.swap(i, j);
        }

        for slot in 0..32 {
            let orig_idx = perm[slot];
            let a = (next_u64(&mut rng) & 0xFF) as u8;
            let b = (next_u64(&mut rng) & 0xFF) as u8;
            let rot = ((next_u64(&mut rng) % 7) + 1) as u32;
            let add = (next_u64(&mut rng) & 0xFF) as u8;
            // Reconstruct formula:
            //   orig = ((share_c ^ share_a).rotate_right(rot)).wrapping_sub(add) ^ share_b
            // So:
            //   t = (orig ^ b).wrapping_add(add)
            //   c = t.rotate_left(rot) ^ a
            let t = (master[orig_idx] ^ b).wrapping_add(add);
            let c = t.rotate_left(rot) ^ a;
            share_a[slot] = a;
            share_b[slot] = b;
            share_c[slot] = c;
            rots[slot] = rot;
            adds[slot] = add;
        }

        code.push_str(&format!("const LUT_P: [usize; 32] = {:?};\n", perm));
        code.push_str(&format!("const LUT_A: [u8; 32] = {:?};\n", share_a));
        code.push_str(&format!("const LUT_B: [u8; 32] = {:?};\n", share_b));
        code.push_str(&format!("const LUT_C: [u8; 32] = {:?};\n", share_c));
        code.push_str(&format!("const LUT_R: [u32; 32] = {:?};\n", rots));
        code.push_str(&format!("const LUT_D: [u8; 32] = {:?};\n", adds));
        code.push_str(
            r#"
#[inline(never)]
pub(crate) fn stage_bias() -> Option<[u8; 32]> {
    let mut out = [0u8; 32];
    let pa = std::hint::black_box(&LUT_A);
    let pb = std::hint::black_box(&LUT_B);
    let pc = std::hint::black_box(&LUT_C);
    let pr = std::hint::black_box(&LUT_R);
    let pd = std::hint::black_box(&LUT_D);
    let pp = std::hint::black_box(&LUT_P);
    for slot in 0..32 {
        let v = (pc[slot] ^ pa[slot])
            .rotate_right(pr[slot])
            .wrapping_sub(pd[slot])
            ^ pb[slot];
        out[pp[slot]] = std::hint::black_box(v);
    }
    Some(out)
}
"#,
        );
    } else {
        code.push_str(
            r#"
#[inline(never)]
pub(crate) fn stage_bias() -> Option<[u8; 32]> {
    None
}
"#,
        );
    }

    fs::write(&dest, code).expect("write model_vault.rs");
}

fn main() {
    generate_model_vault();

    println!("cargo:rerun-if-changed=assets/icons/gearapp.ico");
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icons/gearapp.ico");
        res.set("ProductName", "GearApp");
        res.set(
            "FileDescription",
            "GearApp — Native HID control center for ATK gaming mice",
        );
        if let Err(err) = res.compile() {
            panic!("Failed compiling Windows icon resource: {err}");
        }
    }
}
