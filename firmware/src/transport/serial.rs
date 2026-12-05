//! Sesja przez port szeregowy (UART2).

use super::Transport;
use anyhow::Context;
use esp_idf_svc::hal::delay::TickType;
use esp_idf_svc::hal::gpio::{AnyIOPin, InputPin, OutputPin};
use esp_idf_svc::hal::uart::{config, Uart, UartDriver};
use esp_idf_svc::hal::units::Hertz;
use session::{DataBits, FlowControl, Parity, SerialSettings, StopBits};

pub struct SerialTransport<'d> {
    uart: UartDriver<'d>,
    summary: String,
}

impl<'d> SerialTransport<'d> {
    pub fn open(
        uart: impl Uart + 'd,
        tx: impl OutputPin + 'd,
        rx: impl InputPin + 'd,
        s: &SerialSettings,
    ) -> anyhow::Result<Self> {
        let cfg = config::Config::default()
            .baudrate(Hertz(s.baud))
            .data_bits(match s.data_bits {
                DataBits::Five => config::DataBits::DataBits5,
                DataBits::Six => config::DataBits::DataBits6,
                DataBits::Seven => config::DataBits::DataBits7,
                DataBits::Eight => config::DataBits::DataBits8,
            })
            .stop_bits(match s.stop_bits {
                StopBits::One => config::StopBits::STOP1,
                StopBits::OneAndHalf => config::StopBits::STOP1P5,
                StopBits::Two => config::StopBits::STOP2,
            });
        let cfg = match s.parity {
            Parity::None => cfg.parity_none(),
            Parity::Even => cfg.parity_even(),
            Parity::Odd => cfg.parity_odd(),
        };
        if s.flow != FlowControl::None {
            // RTS/CTS wymaga dwóch wolnych pinów (zob. board.rs); XON/XOFF
            // dojdzie razem z obsługą przez uart_set_sw_flow_ctrl.
            log::warn!(
                "kontrola przepływu {:?} nie jest jeszcze obsługiwana",
                s.flow
            );
        }
        let uart = UartDriver::new(
            uart,
            tx,
            rx,
            Option::<AnyIOPin>::None,
            Option::<AnyIOPin>::None,
            &cfg,
        )
        .context("nie udało się otworzyć UART")?;
        Ok(SerialTransport {
            uart,
            summary: format!("UART {}", s.summary()),
        })
    }
}

impl Transport for SerialTransport<'_> {
    fn read(&mut self, buf: &mut [u8], timeout_ms: u32) -> anyhow::Result<usize> {
        let ticks = TickType::new_millis(timeout_ms as u64).ticks();
        match self.uart.read(buf, ticks) {
            Ok(n) => Ok(n),
            // Brak danych w zadanym czasie to normalna sytuacja, nie błąd łącza.
            Err(e)
                if e.code() == esp_idf_svc::sys::ESP_ERR_TIMEOUT as esp_idf_svc::sys::esp_err_t =>
            {
                Ok(0)
            }
            Err(e) => Err(e.into()),
        }
    }

    fn write_all(&mut self, mut data: &[u8]) -> anyhow::Result<()> {
        while !data.is_empty() {
            let n = self.uart.write(data)?;
            data = &data[n..];
        }
        Ok(())
    }

    fn describe(&self) -> String {
        self.summary.clone()
    }
}
