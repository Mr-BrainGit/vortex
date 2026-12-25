//! Ports série de cet ordinateur.

use serde::Serialize;
use serialport::{ErrorKind, SerialPortType};
use tokio_serial::{SerialPortBuilderExt, SerialStream};
use ts_rs::TS;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::storage::{FlowControl, Parity, SerialOptions};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct SerialPort {
    pub name: String,
    /// Nom de l'adaptateur USB, s'il en donne un.
    pub product: Option<String>,
}

pub fn list() -> AppResult<Vec<SerialPort>> {
    let found = serialport::available_ports().map_err(|_| {
        AppError::new(ErrorCode::Internal, "Les ports série de cet ordinateur n'ont pas pu être lus.")
    })?;
    let mut ports: Vec<SerialPort> = found
        .into_iter()
        // Sous macOS, chaque port a deux noms. « tty » attend un signal que peu de câbles envoient.
        .filter(|port| !port.port_name.starts_with("/dev/tty.") && !port.port_name.contains("Bluetooth"))
        .map(|port| SerialPort {
            product: match port.port_type {
                SerialPortType::UsbPort(usb) => usb.product.as_deref().and_then(clean),
                _ => None,
            },
            name: port.port_name,
        })
        .collect();
    ports.sort_by(|a, b| (a.product.is_none(), &a.name).cmp(&(b.product.is_none(), &b.name)));
    Ok(ports)
}

/// Ce nom vient d'un appareil branché : il est raccourci et débarrassé de ses caractères de contrôle.
fn clean(name: &str) -> Option<String> {
    let name: String = name.chars().filter(|c| !c.is_control()).take(80).collect();
    Some(name.trim().to_owned()).filter(|name| !name.is_empty())
}

pub fn open(name: &str, options: &SerialOptions) -> AppResult<SerialStream> {
    // Un pseudo-terminal de macOS, utilisé par les tests, refuse toute vitesse. Zéro la laisse telle quelle.
    let baud_rate = if cfg!(all(test, target_os = "macos")) { 0 } else { options.baud_rate };
    let builder = tokio_serial::new(name, baud_rate)
        .data_bits(match options.data_bits {
            5 => serialport::DataBits::Five,
            6 => serialport::DataBits::Six,
            7 => serialport::DataBits::Seven,
            _ => serialport::DataBits::Eight,
        })
        .parity(match options.parity {
            Parity::None => serialport::Parity::None,
            Parity::Even => serialport::Parity::Even,
            Parity::Odd => serialport::Parity::Odd,
        })
        .stop_bits(if options.stop_bits == 2 { serialport::StopBits::Two } else { serialport::StopBits::One })
        .flow_control(match options.flow_control {
            FlowControl::None => serialport::FlowControl::None,
            FlowControl::Software => serialport::FlowControl::Software,
            FlowControl::Hardware => serialport::FlowControl::Hardware,
        });
    builder.open_native_async().map_err(|error| explain(&error, name))
}

fn explain(error: &serialport::Error, name: &str) -> AppError {
    use std::io::ErrorKind as Io;
    let (message, action) = match error.kind() {
        ErrorKind::Io(Io::PermissionDenied) => (
            format!("Vous n'avez pas le droit d'utiliser le port « {name} »."),
            "Un autre programme l'utilise peut-être. Sous Linux, votre compte doit être dans le groupe « dialout ».",
        ),
        ErrorKind::NoDevice | ErrorKind::Io(Io::NotFound) => (
            format!("Le port « {name} » est introuvable ou déjà utilisé."),
            "Vérifiez le câble, son pilote, et qu'aucun autre terminal ne l'a ouvert.",
        ),
        ErrorKind::InvalidInput | ErrorKind::Io(Io::InvalidInput) => (
            format!("Le port « {name} » n'accepte pas ces réglages."),
            "Choisissez une vitesse et un format que votre adaptateur connaît.",
        ),
        _ => (
            format!("Le port « {name} » n'a pas pu être ouvert."),
            "Vérifiez le câble, et qu'aucun autre programme ne l'utilise.",
        ),
    };
    AppError::new(ErrorCode::SshUnreachable, message).action(action).detail(error.description.clone())
}
