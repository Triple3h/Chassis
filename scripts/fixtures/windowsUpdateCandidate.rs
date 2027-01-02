//! 仅供 win:update-test 使用。候选自检成功，安装后模拟版本不符或启动即退出。
fn main() {
    if !std::env::args().any(|arg| arg == "--hot-probe") {
        std::process::exit(23);
    }
    let exe = std::env::current_exe().unwrap();
    let dir = exe.parent().unwrap();
    let version = if dir.ends_with("current") && dir.join("resources/wrong-version").exists() {
        "0.0.0-invalid"
    } else {
        env!("TEST_PACKAGE_VERSION")
    };
    println!(
        r#"{{"platform":"windows","arch":"{}","version":"{}","bundle":{:?}}}"#,
        std::env::consts::ARCH,
        version,
        dir.display().to_string()
    );
}
