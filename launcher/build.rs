// The program's icon: made by scripts\build-launcher.ps1 from the player's own
// copy of the game (launcher\art\icon.ico, git-ignored). Without it the
// program builds with no icon.
fn main() {
    println!("cargo:rerun-if-changed=art/icon.ico");
    let icon = std::path::Path::new("art/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        if icon.exists() {
            res.set_icon("art/icon.ico");
        }
        res.set("ProductName", "X2Win Launcher");
        res.set("FileDescription", "X2Win: GTA VI (Xbox Series version) on PC");
        if let Err(e) = res.compile() {
            println!("cargo:warning=no icon resource: {e}");
        }
    }
}
