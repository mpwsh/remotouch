fn main() {
    ui_kit::write_fill_tr("slint/tr.slint");
    slint_build::compile_with_config("slint/main.slint", ui_kit::config())
        .expect("slint build failed");
}
