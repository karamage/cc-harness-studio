fn main() {
    // 初回クローン直後（ui/dist 未生成時）でも rust-embed がコンパイルエラーにならないようディレクトリを保証する
    let dist = std::path::Path::new("../../ui/dist");
    let _ = std::fs::create_dir_all(dist);
    println!("cargo:rerun-if-changed=../../ui/dist");
}
