fn main() {
    // Opcja ESP-IDF sprawdzana w transport/bluetooth.rs; embuild ustawia ją
    // tylko, gdy SSP jest włączone, więc trzeba ją zadeklarować.
    println!("cargo::rustc-check-cfg=cfg(esp_idf_bt_ssp_enabled)");
    embuild::espidf::sysenv::output();
}
