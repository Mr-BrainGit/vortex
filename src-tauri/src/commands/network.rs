use std::time::Duration;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::network::probe::{ProbeOutcome, probe};
use crate::storage::check_host;

#[tauri::command]
pub async fn connection_probe(host: String, port: u16, timeout_seconds: u16) -> AppResult<ProbeOutcome> {
    let host = check_host(&host)?;
    if port == 0 {
        return Err(AppError::invalid("Le port doit être compris entre 1 et 65535."));
    }
    let timeout = Duration::from_secs(u64::from(timeout_seconds.clamp(1, 300)));
    tauri::async_runtime::spawn_blocking(move || probe(&host, port, timeout))
        .await
        .map_err(|_| AppError::new(ErrorCode::Internal, "Le test a été interrompu."))
}
