//! Montowanie karty microSD (SPI) pod `/sdcard`.

use esp_idf_svc::fs::fatfs::Fatfs;
use esp_idf_svc::hal::gpio::{AnyIOPin, InputPin, OutputPin};
use esp_idf_svc::hal::peripheral::Peripheral;
use esp_idf_svc::hal::spi::{config::DriverConfig, Dma, SpiAnyPins, SpiDriver};
use esp_idf_svc::io::vfs::MountedFatfs;
use esp_idf_svc::sd::{spi::SdSpiHostDriver, SdCardConfiguration, SdCardDriver};

pub const MOUNT_POINT: &str = "/sdcard";
/// Katalog z konfiguracją terminala na karcie.
pub const CONFIG_DIR: &str = "/sdcard/vga32term";

/// Montuje kartę. Zwrócony obiekt trzeba trzymać: jego zwolnienie odmontowuje kartę.
pub fn mount(
    spi: impl Peripheral<P = impl SpiAnyPins> + 'static,
    sclk: impl Peripheral<P = impl OutputPin> + 'static,
    mosi: impl Peripheral<P = impl OutputPin> + 'static,
    miso: impl Peripheral<P = impl InputPin> + 'static,
    cs: impl Peripheral<P = impl OutputPin> + 'static,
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
    let card = SdCardDriver::new_spi(host, &SdCardConfiguration::new())?;
    let mounted = MountedFatfs::mount(Fatfs::new_sdcard(0, card)?, MOUNT_POINT, 4)?;
    Ok(mounted)
}
