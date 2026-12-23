use std::{env, fs, io::Write, path::PathBuf};

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    let font = "assets/fonts/HarmonyOS_Sans_SC_Regular.ttf";
    println!("cargo:rerun-if-changed={font}");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut encoder = flate2::write::ZlibEncoder::new(
        fs::File::create(out.join("harmony.ttf.z"))?,
        flate2::Compression::default(),
    );
    encoder.write_all(&fs::read(font)?)?;
    encoder.finish()?;

    // Use normal user privileges for monitoring. The UI requests elevation on
    // demand; per-user settings do not need a UAC prompt at startup.
    #[cfg(windows)]
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/app.rc");
        println!("cargo:rerun-if-changed=assets/app.manifest");
        println!("cargo:rerun-if-changed=assets/app.ico");
        let version = env!("CARGO_PKG_VERSION");
        let definitions = [
            format!("APP_VERSION={},0", version.replace('.', ",")),
            format!("APP_VERSION_STR=\"{version}\""),
        ];
        embed_resource::compile("assets/app.rc", definitions.iter().map(String::as_str))
            .manifest_required()
            .expect("Failed to embed the Windows application manifest");
    }
    Ok(())
}
