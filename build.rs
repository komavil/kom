// SPDX-License-Identifier: AGPL-3.0-or-later
// Embeds the Windows icons (docs/logo/kom.ico; notification area: docs/logo/kom-barre-clair.ico and
// kom-barre-sombre.ico, made by tools/icone_barre.py), the application manifest (src/kom.manifest) and version resources (src/kom.rc.in, version = Cargo package
// version = VERSION file).
fn main() {
    println!("cargo:rerun-if-changed=src/kom.rc.in");
    println!("cargo:rerun-if-changed=docs/logo/kom.ico");
    println!("cargo:rerun-if-changed=docs/logo/kom-barre-clair.ico");
    println!("cargo:rerun-if-changed=docs/logo/kom-barre-sombre.ico");
    println!("cargo:rerun-if-changed=src/kom.manifest");
    let ico = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("docs/logo/kom.ico");
    assert!(ico.is_file(), "docs/logo/kom.ico missing");
    let ico = ico.display().to_string().replace('\\', "\\\\");   // absolute path, backslashes escaped for rc
    let rc_path = |f: &str| {
        let p = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join(f);
        assert!(p.is_file(), "{f} missing (python3 tools/icone_barre.py)");
        p.display().to_string().replace('\\', "\\\\")
    };
    let (tray_light, tray_dark) = (rc_path("docs/logo/kom-barre-clair.ico"), rc_path("docs/logo/kom-barre-sombre.ico"));
    let man = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("src/kom.manifest");
    assert!(man.is_file(), "src/kom.manifest missing");
    let man = man.display().to_string().replace('\\', "\\\\");
    println!("cargo:rerun-if-env-changed=KOM_UPDATE_REPO");
    let v = std::env::var("CARGO_PKG_VERSION").unwrap();
    // FILEVERSION / PRODUCTVERSION: four numbers only, the pre-release identifier stays in the text strings
    let rc_v = format!("{},0", v.split(['-', '+']).next().unwrap().replace('.', ","));
    let rc = std::fs::read_to_string("src/kom.rc.in").unwrap().replace("@VERSION_RC@", &rc_v).replace("@VERSION@", &v).replace("@ICON_TRAY_LIGHT@", &tray_light).replace("@ICON_TRAY_DARK@", &tray_dark).replace("@ICON@", &ico).replace("@MANIFEST@", &man);
    let out = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("kom.rc");
    std::fs::write(&out, rc).unwrap();
    embed_resource::compile(&out, embed_resource::NONE).manifest_required().unwrap();   // fail if no resource compiler (RC = llvm-rc)
}
