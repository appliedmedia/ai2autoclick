// uniffi-bindgen.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Worktree-local Swift binding generator; reports exact compiled version identity on `--build-info`.

fn main() {
    if std::env::args().skip(1).eq(["--build-info"]) {
        println!(
            "{}",
            serde_json::json!({
                "version": ai2autoclick_client::build_info::VERSION,
                "stamp": ai2autoclick_client::build_info::STAMP,
            })
        );
        return;
    }
    uniffi::uniffi_bindgen_main();
}
// end uniffi-bindgen.rs
