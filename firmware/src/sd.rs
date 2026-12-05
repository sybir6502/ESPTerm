//! Montowanie karty microSD (SPI) pod `/sdcard`.

use esp_idf_svc::fs::fatfs::Fatfs;
use esp_idf_svc::hal::gpio::{AnyIOPin, InputPin, OutputPin};
use esp_idf_svc::hal::sd::{spi::SdSpiHostDriver, SdCardConfiguration, SdCardDriver};
use esp_idf_svc::hal::spi::{config::DriverConfig, Dma, SpiAnyPins, SpiDriver};
use esp_idf_svc::io::vfs::MountedFatfs;

pub const MOUNT_POINT: &str = "/sdcard";
/// Katalog z konfiguracją terminala na karcie.
pub const CONFIG_DIR: &str = "/sdcard/vga32term";

/// Montuje kartę. Zwrócony obiekt trzeba trzymać: jego zwolnienie odmontowuje kartę.
pub fn mount(
    spi: impl SpiAnyPins + 'static,
    sclk: impl OutputPin + 'static,
    mosi: impl OutputPin + 'static,
    miso: impl InputPin + 'static,
    cs: impl OutputPin + 'static,
) -> anyhow::Result<impl Sized> {
    let spi = SpiDriver::new(
        spi,
        sclk,
        mosi,
        Some(miso),
        &DriverConfig::default().dma(Dma::Auto(4096)),
    )?;
    let host = SdSpiHostDriver::new(
        spi,
        Some(cs),
        AnyIOPin::none(),
        AnyIOPin::none(),
        AnyIOPin::none(),
        None,
    )?;
    // Linie karty w trybie SPI muszą mieć podciągnięcie do 3,3 V, a GPIO2
    // (MISO) ma po starcie domyślnie pull-down. Wewnętrzne pull-upy (~45 kΩ)
    // nie zastąpią zewnętrznych 10 kΩ, ale przy wolnej inicjalizacji karty
    // zwykle wystarczają.
    for pin in [
        crate::board::SD_MISO,
        crate::board::SD_MOSI,
        crate::board::SD_CLK,
        crate::board::SD_CS,
    ] {
        unsafe {
            esp_idf_svc::sys::gpio_set_pull_mode(
                pin as i32,
                esp_idf_svc::sys::gpio_pull_mode_t_GPIO_PULLUP_ONLY,
            );
        }
    }
    let card = SdCardDriver::new_spi(host, &SdCardConfiguration::new())?;
    let mounted = MountedFatfs::mount(Fatfs::new_sdcard(0, card)?, MOUNT_POINT, 4)?;
    Ok(mounted)
}
