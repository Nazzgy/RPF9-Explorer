use flate2::{Compression, write::ZlibEncoder};
use std::{
    env, fs,
    io::{self, Write},
    path::PathBuf,
};

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-env-changed=RPF9_VOCABULARY");
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("names.z");
    let mut compressed = ZlibEncoder::new(fs::File::create(out)?, Compression::fast());
    if let Some(path) = env::var_os("RPF9_VOCABULARY").filter(|p| !p.is_empty()) {
        let path = PathBuf::from(path).canonicalize()?;
        println!("cargo:rerun-if-changed={}", path.display());
        let mut f = fs::File::open(path)?;
        if f.metadata()?.len() > 128 << 20 {
            return Err(io::Error::other("Vocabulary exceeds 128 MiB"));
        }
        io::copy(&mut f, &mut compressed)?;
    }
    compressed.flush()?;
    compressed.finish()?;
    Ok(())
}
