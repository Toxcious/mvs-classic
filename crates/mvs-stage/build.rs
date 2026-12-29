//! Assemble the editable Switchyard example for the offline creator tools.

fn main() {
    println!("cargo:rerun-if-changed=src/logic/switchyard.wat");
    let bytes = wat::parse_file("src/logic/switchyard.wat").expect("Switchyard stage script");
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo build directory"));
    std::fs::write(out.join("switchyard.wasm"), bytes).expect("write the example");
}
