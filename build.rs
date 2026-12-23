fn main() {
    println!("cargo:rerun-if-changed=web/dist");
    println!("cargo:rerun-if-changed=migrations");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        for file in [
            "judge/contract/worker.cjs",
            "judge/contract/bundle.cjs",
            "judge/contract/package-lock.json",
            "web/package-lock.json",
        ] {
            println!("cargo:rerun-if-changed={file}");
        }
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        let status = std::process::Command::new("node")
            .arg("judge/contract/bundle.cjs")
            .arg(out.join("hardhat-worker.cjs"))
            .status()
            .expect("Node.js 24 required");
        assert!(
            status.success(),
            "install web and judge/contract dependencies before building"
        );
    }
}
