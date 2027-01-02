use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let repo_root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .unwrap();

    let app_manifest = repo_root.join("src").join("app.manifest");
    println!("cargo:rerun-if-changed={}", app_manifest.display());
    if app_manifest.exists() {
        println!("cargo:rustc-link-arg-bin=iDock=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bin=iDock=/MANIFESTINPUT:{}",
            app_manifest.display()
        );
    }

    // Embed the original iDock.ico as resource ID 1 so Explorer / taskbar / shortcuts
    // display the native high-DPI application icon.
    let icon_path = repo_root.join("src").join("Assets").join("iDock.ico");
    println!("cargo:rerun-if-changed={}", icon_path.display());
    if icon_path.exists() {
        let rc_file = out_dir.join("idock_icon.rc");
        let res_file = out_dir.join("idock_icon.res");
        let escaped = icon_path.to_string_lossy().replace('\\', "\\\\");
        let license = manifest_dir.join("../idock-ui/fonts/inter/OFL.txt");
        println!("cargo:rerun-if-changed={}", license.display());
        let license = license.to_string_lossy().replace('\\', "\\\\");
        let version = env!("CARGO_PKG_VERSION");
        let numbers = version.replace('.', ",");
        let resources = format!(r#"1 ICON "{escaped}"
INTER_OFL RCDATA "{license}"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
FILEOS 0x40004
FILETYPE 1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "FileDescription", "iDock"
            VALUE "FileVersion", "{version}.0"
            VALUE "ProductName", "iDock"
            VALUE "ProductVersion", "{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#);
        if std::fs::write(&rc_file, resources).is_ok()
            && let Some(rc_exe) = find_rc_exe()
            && Command::new(rc_exe)
                .args(["/nologo", "/fo"])
                .arg(&res_file)
                .arg(&rc_file)
                .status()
                .is_ok_and(|s| s.success())
        {
            println!("cargo:rustc-link-arg-bin=iDock={}", res_file.display());
        }
    }

    // Delay-load all heavy graphics DLLs for the `iDock` binary ONLY so:
    // 1. `--taskbar-guard` and `--restore-window` NEVER map D3D11/D2D1/DWrite/DComp (~1-2 MiB RAM!)
    // 2. `--low-memory` NEVER loads D3D11/DirectComposition
    // 3. Test harnesses receive zero LNK4199 warnings.
    println!("cargo:rustc-link-lib=delayimp");
    for dll in ["d3d11.dll", "d2d1.dll", "dwrite.dll", "dcomp.dll", "magnification.dll"] {
        println!("cargo:rustc-link-arg-bin=iDock=/DELAYLOAD:{dll}");
    }
}

fn find_rc_exe() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let kits = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(&kits)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join("x64").join("rc.exe").exists())
        .collect();
    versions.sort();
    versions.pop().map(|p| p.join("x64").join("rc.exe"))
}
