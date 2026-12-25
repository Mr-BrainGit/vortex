use std::time::Duration;

use tauri::State;
use tauri::ipc::Channel;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::network::dns::{self, DnsAnswer, DnsKind};
use crate::network::http::{self, HttpRequest, HttpResponse};
use crate::network::ports::{self, ScanProgress, ScanReport};
use crate::network::probe::{ProbeOutcome, probe};
use crate::network::route::{self, RouteProbe, RouteReport};
use crate::network::tcp::{self, TcpReport};
use crate::network::tls::{self, TlsReport};
use crate::network::whois::{self, WhoisAnswer};
use crate::state::AppState;
use crate::storage::check_host;

/// Un test TCP n'est pas un moyen d'envoyer un fichier.
const MAX_TCP_TEXT: usize = 16 * 1024;

fn check_port(port: u16) -> AppResult<()> {
    if port == 0 {
        return Err(AppError::invalid("Le port doit être compris entre 1 et 65535."));
    }
    Ok(())
}

#[tauri::command]
pub async fn connection_probe(host: String, port: u16, timeout_seconds: u16) -> AppResult<ProbeOutcome> {
    let host = check_host(&host)?;
    check_port(port)?;
    let timeout = Duration::from_secs(u64::from(timeout_seconds.clamp(1, 300)));
    tauri::async_runtime::spawn_blocking(move || probe(&host, port, timeout))
        .await
        .map_err(|_| AppError::new(ErrorCode::Internal, "Le test a été interrompu."))
}

/// Arrête l'outil lancé sous cet identifiant. Sa commande rend alors `null`.
#[tauri::command]
pub fn tool_stop(state: State<'_, AppState>, run: String) {
    state.runs.stop(&run);
}

/// Sans `text`, rien n'est envoyé au service.
#[tauri::command]
pub async fn tcp_test(
    state: State<'_, AppState>,
    run: String,
    host: String,
    port: u16,
    text: Option<String>,
) -> AppResult<Option<TcpReport>> {
    let host = check_host(&host)?;
    check_port(port)?;
    if text.as_ref().is_some_and(|text| text.len() > MAX_TCP_TEXT) {
        return Err(AppError::invalid("Ce texte est trop long pour un test : 16 Kio au plus."));
    }
    state.runs.run(&run, tcp::test(&host, port, text.as_deref())).await
}

/// Ping ou traceroute. Chaque ligne arrive par `channel`.
#[tauri::command]
pub async fn route_probe(
    state: State<'_, AppState>,
    run: String,
    host: String,
    probe: RouteProbe,
    channel: Channel<String>,
) -> AppResult<Option<RouteReport>> {
    let host = check_host(&host)?;
    state.runs.run(&run, route::run(&host, probe, |line| drop(channel.send(line)))).await
}

#[tauri::command]
pub async fn dns_lookup(
    state: State<'_, AppState>,
    run: String,
    name: String,
    kind: DnsKind,
    server: Option<String>,
) -> AppResult<Option<DnsAnswer>> {
    state.runs.run(&run, dns::lookup(&name, kind, server.as_deref())).await
}

#[tauri::command]
pub async fn whois_lookup(
    state: State<'_, AppState>,
    run: String,
    name: String,
) -> AppResult<Option<Vec<WhoisAnswer>>> {
    state.runs.run(&run, whois::lookup(&name)).await
}

/// `authorized` : l'utilisateur vient de confirmer qu'il a le droit de tester cette machine.
#[tauri::command]
pub async fn port_scan(
    state: State<'_, AppState>,
    run: String,
    host: String,
    ports: String,
    authorized: bool,
    channel: Channel<ScanProgress>,
) -> AppResult<Option<ScanReport>> {
    let host = check_host(&host)?;
    let ports = ports::parse(&ports)?;
    let progress = |step| drop(channel.send(step));
    state.runs.run(&run, ports::scan(&host, &ports, authorized, progress)).await
}

#[tauri::command]
pub async fn tls_inspect(
    state: State<'_, AppState>,
    run: String,
    host: String,
    port: u16,
) -> AppResult<Option<TlsReport>> {
    let host = check_host(&host)?;
    check_port(port)?;
    state.runs.run(&run, tls::inspect(&host, port)).await
}

#[tauri::command]
pub async fn http_send(
    state: State<'_, AppState>,
    run: String,
    request: HttpRequest,
) -> AppResult<Option<HttpResponse>> {
    state.runs.run(&run, http::send(request)).await
}
