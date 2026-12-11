// Embeds what the installer puts in the game folder: the icon library, the default truekeys.ini and
// the earlier defaults (for upgrading a user's ini), and the runtime built as the stand-in DLL. The
// DLL goes inside the Linux installer only (deflated), so that one stays a single file; the Windows
// installer reads it from beside itself (src/payload.rs) and keeps only its size and SHA-256, since
// anti-virus scanners read an exe carrying another program as a dropper. Build those first
// (README.md, Build). For Windows it also links the resources in res/ (icon, manifest, version
// information).
use std::path::{Path, PathBuf};

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("..");
    let need = |rel: &str| -> PathBuf {
        let p = root.join(rel);
        println!("cargo:rerun-if-changed={}", p.display());
        if !p.is_file() {
            panic!("{} is missing: build it first (README.md, Build: the stand-in DLL and the icon library)", p.display());
        }
        p.canonicalize().unwrap()
    };
    let standin = need("target/standin/x86_64-pc-windows-msvc/release/truekeys_runtime.dll");
    let pengvin = (std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os != "windows")).then(|| need("target/pengvin/x86_64-pc-windows-msvc/release/truekeys_runtime.dll"));
    let library = need("out/input_icons_truekeys.gfx");
    let ini = need("config/truekeys.ini");
    let previous_dir = root.join("config/previous");
    println!("cargo:rerun-if-changed={}", previous_dir.display());
    let mut previous: Vec<PathBuf> = std::fs::read_dir(&previous_dir)
        .map(|d| d.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "ini")).collect())
        .unwrap_or_default();
    previous.sort();
    let lit = |p: &Path| format!("{:?}", p.canonicalize().unwrap().display().to_string());
    let mut code = String::new();
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let windows = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows");
    let standin_bytes = std::fs::read(&standin).unwrap();
    let sha256 = |bytes: &[u8]| -> String {
        use sha2::Digest;
        sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
    };
    let standin_sha256 = sha256(&standin_bytes);
    let deflate = |name: &str, bytes: &[u8]| {
        let deflated = out_dir.join(name);
        std::fs::write(&deflated, miniz_oxide::deflate::compress_to_vec(bytes, 10)).unwrap();
        lit(&deflated)
    };
    if !windows {
        code.push_str(&format!("pub static STANDIN_DEFLATED: &[u8] = include_bytes!({});\n", deflate("standin.dll.deflate", &standin_bytes)));
    }
    // The stand-in for PengVIn, a Linux host: in the Linux installer only.
    if let Some(p) = &pengvin {
        let bytes = std::fs::read(p).unwrap();
        code.push_str(&format!("pub static PENGVIN_DEFLATED: &[u8] = include_bytes!({});\n", deflate("pengvin.dll.deflate", &bytes)));
        code.push_str(&format!("pub const PENGVIN_LEN: usize = {};\n", bytes.len()));
        code.push_str(&format!("pub const PENGVIN_SHA256: &str = {:?};\n", sha256(&bytes)));
    }
    code.push_str(&format!("pub const STANDIN_LEN: usize = {};\n", standin_bytes.len()));
    code.push_str(&format!("pub const STANDIN_SHA256: &str = {standin_sha256:?};\n"));
    code.push_str(&format!("pub static LIBRARY: &[u8] = include_bytes!({});\n", lit(&library)));
    code.push_str(&format!("pub static INI: &str = include_str!({});\n", lit(&ini)));
    code.push_str("pub static PREVIOUS_INIS: &[(&str, &str)] = &[\n");
    for p in &previous {
        let name = p.file_name().unwrap().to_string_lossy();
        code.push_str(&format!("    ({:?}, include_str!({})),\n", name, lit(p)));
    }
    code.push_str("];\n");
    std::fs::write(out_dir.join("payload.rs"), code).unwrap();

    if windows {
        resources(&root.join("installer/res"), &out_dir);
    }
}

/// Fills in res/'s templates (version, file paths) and links them into the exe.
fn resources(res: &Path, out_dir: &Path) {
    for f in ["truekeys-installer.rc", "truekeys-installer.manifest", "truekeys.ico"] {
        println!("cargo:rerun-if-changed={}", res.join(f).display());
    }
    let ver = std::env::var("CARGO_PKG_VERSION").unwrap();
    let parts: Vec<u16> = ver.split(['.', '-', '+']).take(3).map(|p| p.parse().unwrap_or(0)).collect();
    let (major, minor, patch) = (parts[0], parts.get(1).copied().unwrap_or(0), parts.get(2).copied().unwrap_or(0));
    // Resource-script strings: forward slashes need no escaping; no `\\?\` verbatim prefix.
    let path = |p: PathBuf| p.canonicalize().unwrap().display().to_string().trim_start_matches(r"\\?\").replace('\\', "/");
    let manifest = std::fs::read_to_string(res.join("truekeys-installer.manifest"))
        .unwrap()
        .replace("@VER4@", &format!("{major}.{minor}.{patch}.0"));
    let manifest_out = out_dir.join("truekeys-installer.manifest");
    std::fs::write(&manifest_out, manifest).unwrap();
    let rc = std::fs::read_to_string(res.join("truekeys-installer.rc"))
        .unwrap()
        .replace("@ICON@", &path(res.join("truekeys.ico")))
        .replace("@MANIFEST@", &path(manifest_out))
        .replace("@VER_COMMAS@", &format!("{major}, {minor}, {patch}"))
        .replace("@VER@", &ver);
    let rc_out = out_dir.join("truekeys-installer.rc");
    std::fs::write(&rc_out, rc).unwrap();
    embed_resource::compile(&rc_out, embed_resource::NONE).manifest_required().unwrap();
}
