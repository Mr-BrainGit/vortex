//! Bureau à distance par RDP. Le cœur joint le serveur, vérifie son certificat, s'identifie et décode l'image.
//! L'ancienne protection de RDP, sans certificat, n'est jamais acceptée.

mod clipboard;
mod keys;
mod layout;
mod session;
mod viewer;
mod wire;

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use ironrdp::cliprdr::CliprdrClient;
use ironrdp::connector::sspi::generator::NetworkRequest;
use ironrdp::connector::sspi::network_client::NetworkProtocol;
use ironrdp::connector::{
    BitmapConfig, ClientConnector, ClientConnectorState, Config, ConnectionOutcome, ConnectionResult,
    ConnectorError, ConnectorErrorExt, ConnectorErrorKind, ConnectorResult, Credentials, DesktopSize,
};
use ironrdp::displaycontrol::client::DisplayControlClient;
use ironrdp::dvc::DrdynvcClient;
use ironrdp::pdu::gcc::{ConnectionType, KeyboardType, RdpVersion};
use ironrdp::pdu::nego::NegoRequestData;
use ironrdp::pdu::rdp::capability_sets::{MajorPlatformType, RailSupportLevel, client_codecs_capabilities};
use ironrdp::pdu::rdp::client_info::{CompressionType, PerformanceFlags, TimezoneInfo};
use ironrdp_tokio::{NetworkClient, TokioFramed};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tokio::time::timeout;

use crate::error::{AppError, ErrorCode};
use crate::login::Login;
use crate::network::trust::{self, Guard};
use crate::secret::Secret;
use crate::ssh::dialogue::{Connected, Dialogue, Step, Stop};
use crate::ssh::{self, Context, Link, Size, Stream};
use crate::storage::{Hop, Route};
use clipboard::{Board, Note};
use layout::Layout;
use wire::Wire;

const PORT: u16 = 3389;
/// Le panneau donne sa taille en s'affichant. Au-delà, une taille courante suffit.
const SIZE_WAIT: Duration = Duration::from_secs(1);
/// Au-delà, le serveur a pu se lasser d'attendre le mot de passe : la connexion est reprise.
const PATIENCE: Duration = Duration::from_secs(5);
const MAX_TICKET: u32 = 1024 * 1024;

type Framed = TokioFramed<Wire>;

pub struct Screen {
    pub info: Connected,
    framed: Framed,
    result: ConnectionResult,
    notes: mpsc::UnboundedReceiver<Note>,
    size: DesktopSize,
    name: String,
    /// Celle qui a été annoncée.
    layout: Layout,
    /// La connexion au bastion doit vivre aussi longtemps que l'écran.
    _bastion: Option<Link>,
}

/// Joint le serveur et s'identifie. Le mot de passe n'est demandé qu'une fois le certificat vérifié.
pub async fn open(
    context: &Context,
    route: &Route,
    dialogue: &Dialogue,
    size: &mut watch::Receiver<Size>,
) -> Result<Screen, Stop> {
    let hop = route.hops.last().ok_or_else(|| AppError::invalid("Cette connexion n'a pas de serveur."))?;
    let guard = Guard::new(&context.database, hop)?;
    let limit = Duration::from_secs(u64::from(hop.timeout_seconds));
    let layout = tokio::task::spawn_blocking(Layout::of_system).await.unwrap_or_default();
    let mut bastion = None;
    let mut login: Option<Login<'_>> = None;
    let mut password: Option<Secret> = None;
    let mut refused = false;
    loop {
        let reached = ssh::reach(context, route, dialogue, bastion.take()).await?;
        bastion = reached.bastion;
        let user = login.as_ref().map_or("", |login| login.user.as_str());
        let secret = password.as_ref().map_or("", |secret| secret.expose());
        let desktop = desktop(size).await;
        let (sender, notes) = mpsc::unbounded_channel();
        let mut connector = ClientConnector::new(config(user, secret, desktop, layout), client())
            .with_static_channel(CliprdrClient::new(Box::new(Board(sender))))
            .with_static_channel(
                DrdynvcClient::new().with_dynamic_channel(DisplayControlClient::new(|_| Ok(Vec::new()))),
            );
        let met = timeout(limit, meet(reached.stream, &mut connector, &guard, hop)).await;
        let (upgraded, framed, key) = match met.unwrap_or_else(|_| Err(silent(hop))) {
            Ok(met) => met,
            Err(error) => {
                if guard.ask(&context.database, dialogue, hop).await? {
                    continue;
                }
                return Err(error.into());
            }
        };
        dialogue.step(&hop.name, Step::Authenticating);
        if password.is_none() {
            let login = match &mut login {
                Some(login) => login,
                None => login.insert(Login::new(hop, &address(hop), context, dialogue).await?),
            };
            password = Some(login.password(refused).await?);
            // Les identifiants font partie de la demande : elle est refaite avec eux.
            continue;
        }
        let network = Tickets { limit, direct: reached.via.is_empty() };
        let (outcome, framed) = finish(upgraded, connector, framed, network, hop, key).await?;
        let result = match outcome {
            Ok(ConnectionOutcome::Connected(result)) => result,
            Ok(ConnectionOutcome::Redirected(_)) => return Err(redirected(hop).into()),
            Err(error) => {
                if wrong_password(&error) {
                    (password, refused) = (None, true);
                    continue;
                }
                return Err(interrupted(hop, &error).into());
            }
        };
        let info = Connected {
            address: reached.address,
            username: user.to_owned(),
            encrypted: true,
            via: reached.via,
            ..Connected::default()
        };
        // Un serveur sans identification préalable montre lui-même son écran d'accueil : rien ne dit encore
        // que le mot de passe est bon.
        if let Some(login) = &mut login
            && result.selected_protocol.intersects(checked())
        {
            login.remember().await;
        }
        let size = result.desktop_size;
        return Ok(Screen {
            info,
            framed,
            result,
            notes,
            size,
            name: hop.name.clone(),
            layout,
            _bastion: bastion,
        });
    }
}

/// Protocoles où le serveur vérifie le compte avant d'ouvrir l'écran.
fn checked() -> ironrdp::pdu::nego::SecurityProtocol {
    use ironrdp::pdu::nego::SecurityProtocol;
    SecurityProtocol::HYBRID | SecurityProtocol::HYBRID_EX
}

type Met = (ironrdp_tokio::Upgraded, Framed, Vec<u8>);

/// Choix de la protection, puis TLS. Rien de personnel n'est envoyé avant la fin de cette étape.
async fn meet(
    stream: Box<dyn Stream>,
    connector: &mut ClientConnector,
    guard: &Arc<Guard>,
    hop: &Hop,
) -> Result<Met, AppError> {
    let mut framed = Framed::new(Wire(stream));
    let ready =
        ironrdp_tokio::connect_begin(&mut framed, connector).await.map_err(|error| explain(hop, &error))?;
    if let ClientConnectorState::EnhancedSecurityUpgrade { selected_protocol } = &connector.state
        && selected_protocol.is_standard_rdp_security()
    {
        return Err(unprotected(hop));
    }
    let stream = trust::secure(framed.into_inner_no_leftover().0, guard, hop).await?;
    let key = stream.get_ref().1.peer_certificates().and_then(|chain| public_key(chain.first()?));
    let key = key.ok_or_else(|| unprotected(hop))?;
    let upgraded = ironrdp_tokio::mark_as_upgraded(ready, connector);
    Ok((upgraded, Framed::new(Wire(Box::new(stream))), key))
}

/// Identification puis réglages de l'écran. Sur un fil à part : le compilateur ne peut pas prouver que cette
/// tâche d'IronRDP en change sans danger.
async fn finish(
    upgraded: ironrdp_tokio::Upgraded,
    connector: ClientConnector,
    mut framed: Framed,
    mut network: Tickets,
    hop: &Hop,
    key: Vec<u8>,
) -> Result<(ConnectorResult<ConnectionOutcome>, Framed), AppError> {
    let limit = network.limit.max(PATIENCE);
    let host = hop.host.clone();
    let runtime = tokio::runtime::Handle::current();
    let work = tokio::task::spawn_blocking(move || {
        runtime.block_on(async {
            let work = ironrdp_tokio::connect_finalize(
                upgraded,
                connector,
                &mut framed,
                &mut network,
                host.into(),
                key,
                None,
            );
            let outcome = timeout(limit, work).await.ok()?;
            Some((outcome, framed))
        })
    });
    work.await.ok().flatten().ok_or_else(|| silent(hop))
}

/// Clé publique du certificat. L'identification y est liée : elle ne peut pas être rejouée ailleurs.
fn public_key(der: &[u8]) -> Option<Vec<u8>> {
    let (_, certificate) = x509_parser::parse_x509_certificate(der).ok()?;
    Some(certificate.public_key().subject_public_key.data.to_vec())
}

async fn desktop(size: &mut watch::Receiver<Size>) -> DesktopSize {
    let known = timeout(SIZE_WAIT, size.wait_for(|size| fits(*size))).await;
    match known {
        Ok(Ok(size)) => adjusted(*size),
        _ => DesktopSize { width: 1280, height: 800 },
    }
}

/// Une taille de terminal, en lettres, est plus petite que tout écran.
fn fits(size: Size) -> bool {
    size.columns >= 200 && size.rows >= 200
}

/// La largeur doit être paire.
fn adjusted(size: Size) -> DesktopSize {
    DesktopSize { width: size.columns.clamp(200, 8192) & !1, height: size.rows.clamp(200, 8192) }
}

/// Le serveur reçoit l'adresse du client. La vraie ne le regarde pas.
fn client() -> SocketAddr {
    (Ipv4Addr::UNSPECIFIED, 0).into()
}

/// « DOMAINE\utilisateur », ou un nom seul.
fn account(user: &str) -> (Option<String>, String) {
    match user.split_once('\\') {
        Some((domain, user)) => (Some(domain.to_owned()), user.to_owned()),
        None => (None, user.to_owned()),
    }
}

#[expect(deprecated, reason = "chaque champ doit être nommé, même l'ancien")]
fn config(user: &str, password: &str, desktop_size: DesktopSize, layout: Layout) -> Config {
    let (domain, username) = account(user);
    Config {
        credentials: Credentials::UsernamePassword { username, password: password.to_owned() },
        domain,
        enable_tls: true,
        enable_credssp: true,
        enable_standard_rdp_security: false,
        keyboard_type: KeyboardType::IBM_ENHANCED,
        keyboard_subtype: 0,
        keyboard_layout: layout.code,
        keyboard_functional_keys_count: 12,
        connection_type: ConnectionType::Lan,
        ime_file_name: String::new(),
        dig_product_id: String::new(),
        desktop_size,
        monitor_layout: None,
        bitmap: client_codecs_capabilities(&[]).ok().map(|codecs| BitmapConfig {
            lossy_compression: true,
            color_depth: 32,
            codecs,
            drawing_orders: false,
        }),
        // Sous 420, WALLIX nous croit trop ancien pour changer de taille et ferme la session.
        client_build: 18363,
        client_name: "Vortex".to_owned(),
        client_dir: String::new(),
        platform: MajorPlatformType::UNSPECIFIED,
        enable_server_pointer: true,
        // Sans cela, le nom d'utilisateur partirait en clair avant TLS.
        request_data: Some(NegoRequestData::cookie("vortex".to_owned())),
        autologon: true,
        enable_audio_playback: false,
        enable_audio_capture: false,
        redirect_multiple_audio_devices: false,
        audio_playback_mode: None,
        compression_type: Some(CompressionType::Rdp61),
        pointer_software_rendering: false,
        multitransport_flags: None,
        support_dyn_vc_gfx_protocol: false,
        rdp_version: RdpVersion::V5_PLUS,
        performance_flags: PerformanceFlags::default(),
        desktop_scale_factor: 0,
        desktop_physical_size: None,
        desktop_orientation: None,
        device_scale_factor: None,
        monitor_extended_layout: None,
        relative_mouse_input: false,
        hardware_id: None,
        license_cache: None,
        timezone_info: TimezoneInfo::default(),
        dynamic_time_zone: None,
        alternate_shell: String::new(),
        work_dir: String::new(),
        remote_application_mode: false,
        rail_support_level: RailSupportLevel::empty(),
    }
}

/// Demandes de tickets Kerberos, quand l'ordinateur connaît le domaine du compte.
struct Tickets {
    limit: Duration,
    /// Derrière un bastion, une demande directe trahirait le trajet choisi.
    direct: bool,
}

impl NetworkClient for Tickets {
    async fn send(&mut self, request: &NetworkRequest) -> ConnectorResult<Vec<u8>> {
        if !self.direct || !matches!(request.protocol, NetworkProtocol::Tcp) {
            return Err(ConnectorError::general("contrôleur de domaine hors d'atteinte"));
        }
        let work = async {
            let host = request.url.host_str().unwrap_or_default();
            let mut stream = TcpStream::connect((host, request.url.port().unwrap_or(88))).await?;
            stream.write_all(&request.data).await?;
            let length = stream.read_u32().await?;
            if length > MAX_TICKET {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
            let mut answer = length.to_be_bytes().to_vec();
            stream.take(u64::from(length)).read_to_end(&mut answer).await?;
            Ok::<_, std::io::Error>(answer)
        };
        timeout(self.limit, work)
            .await
            .map_err(|_| ConnectorError::general("contrôleur de domaine silencieux"))?
            .map_err(|error| ConnectorError::custom("contrôleur de domaine", error))
    }
}

fn address(hop: &Hop) -> String {
    if hop.port == PORT { hop.host.clone() } else { format!("{}:{}", hop.host, hop.port) }
}

fn silent(hop: &Hop) -> AppError {
    AppError::new(ErrorCode::SshUnreachable, format!("« {} » ne répond pas à temps.", hop.name))
        .action("Vérifiez votre réseau, puis réessayez.")
}

fn unprotected(hop: &Hop) -> AppError {
    AppError::new(
        ErrorCode::SshProtocol,
        format!("« {} » ne propose que l'ancienne protection de RDP.", hop.name),
    )
    .action("Activez TLS ou l'authentification au niveau du réseau sur ce serveur.")
}

fn redirected(hop: &Hop) -> AppError {
    AppError::new(
        ErrorCode::SshProtocol,
        format!("« {} » renvoie vers un autre serveur, ce que Vortex ne suit pas.", hop.name),
    )
    .action("Connectez-vous directement au serveur de destination.")
}

fn status(error: &ConnectorError) -> Option<u32> {
    let ConnectorErrorKind::Credssp(error) = error.kind() else { return None };
    error.nstatus.map(|status| status.0)
}

/// Refus dont la raison n'est pas le mot de passe, comme un compte verrouillé ou sans droit d'accès.
const OTHER_REASONS: [u32; 12] = [
    0xc000_0022,
    0xc000_006e,
    0xc000_006f,
    0xc000_0070,
    0xc000_0071,
    0xc000_0072,
    0xc000_00dc,
    0xc000_015b,
    0xc000_0193,
    0xc000_0224,
    0xc000_0234,
    0xc000_0413,
];

/// Compte inconnu ou mot de passe faux. Certains serveurs n'en disent rien de précis.
fn wrong_password(error: &ConnectorError) -> bool {
    use ironrdp::connector::sspi::ErrorKind;
    match (error.kind(), status(error)) {
        (_, Some(code)) => !OTHER_REASONS.contains(&code),
        (ConnectorErrorKind::AccessDenied, _) => true,
        (ConnectorErrorKind::Credssp(error), None) => {
            matches!(error.error_type, ErrorKind::LogonDenied | ErrorKind::UnknownCredentials)
        }
        _ => false,
    }
}

/// Le serveur a déjà parlé RDP et montré son certificat : l'adresse et le port sont donc les bons.
fn interrupted(hop: &Hop, error: &ConnectorError) -> AppError {
    let explained = explain(hop, error);
    if explained.code != ErrorCode::SshUnreachable {
        return explained;
    }
    AppError::new(ErrorCode::SshProtocol, format!("L'ouverture du bureau de « {} » a échoué.", hop.name))
        .action("L'adresse et le port sont bons. Réessayez, ou signalez le détail ci-dessous.")
        .detail(error.report().to_string())
}

fn explain(hop: &Hop, error: &ConnectorError) -> AppError {
    let refusal = |action: &str| {
        AppError::new(ErrorCode::SshAuthentication, format!("« {} » refuse ce compte.", hop.name))
            .action(action)
    };
    let explained = match (status(error), error.kind()) {
        (Some(0xc000_0234), _) => {
            refusal("Le compte est verrouillé après trop d'essais. Attendez, puis réessayez.")
        }
        (Some(0xc000_0071 | 0xc000_0224), _) => {
            refusal("Le mot de passe a expiré. Changez-le sur le serveur.")
        }
        (Some(0xc000_0072 | 0xc000_0193), _) => refusal("Le compte est désactivé ou a expiré."),
        (Some(_), _) | (_, ConnectorErrorKind::Credssp(_) | ConnectorErrorKind::AccessDenied) => {
            refusal("Vérifiez que ce compte a le droit d'ouvrir une session à distance.")
        }
        (_, ConnectorErrorKind::Negotiation(_)) => AppError::new(
            ErrorCode::SshProtocol,
            format!("« {} » demande une protection que Vortex ne connaît pas.", hop.name),
        )
        .action("Vérifiez les réglages du bureau à distance sur ce serveur."),
        _ => AppError::new(
            ErrorCode::SshUnreachable,
            format!("« {} » ne répond pas comme un serveur RDP.", hop.name),
        )
        .action("Vérifiez le port, en général 3389."),
    };
    explained.detail(error.report().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_domaine_se_separe_du_compte() {
        assert_eq!(account("BUREAU\\alice"), (Some("BUREAU".into()), "alice".into()));
        assert_eq!(account("alice@exemple.fr"), (None, "alice@exemple.fr".into()));
    }

    /// xrdp 0.9 et WALLIX annoncent une clé de 512 bits dont le premier est nul.
    #[test]
    fn la_cle_de_licence_de_xrdp_et_wallix_est_acceptee() {
        use ironrdp::pdu::rdp::headers::{BasicSecurityHeader, BasicSecurityHeaderFlags};
        use ironrdp::pdu::rdp::server_license::cert::{
            CertificateType, ProprietaryCertificate, RsaPublicKey,
        };
        use ironrdp::pdu::rdp::server_license::{
            ClientNewLicenseRequest, LicenseHeader, PreambleFlags, PreambleType, PreambleVersion,
            ProductInfo, ServerCertificate, ServerLicenseRequest,
        };

        let answer = |last: u8, length: usize| {
            let mut modulus = vec![0xff; length];
            modulus[length - 1] = last;
            modulus.extend([0; 8]);
            let public_key = RsaPublicKey { public_exponent: 65537, modulus };
            let certificate = ProprietaryCertificate { public_key, signature: vec![0; 72] };
            let request = ServerLicenseRequest {
                license_header: LicenseHeader {
                    security_header: BasicSecurityHeader { flags: BasicSecurityHeaderFlags::LICENSE_PKT },
                    preamble_message_type: PreambleType::LicenseRequest,
                    preamble_flags: PreambleFlags::empty(),
                    preamble_version: PreambleVersion::V2,
                    preamble_message_size: 0,
                },
                server_random: vec![1; 32],
                product_info: ProductInfo {
                    version: 0,
                    company_name: String::new().into(),
                    product_id: String::new().into(),
                },
                server_certificate: Some(ServerCertificate {
                    issued_permanently: false,
                    certificate: CertificateType::Proprietary(certificate),
                }),
                scope_list: Vec::new(),
            };
            ClientNewLicenseRequest::from_server_license_request(&request, &[2; 32], &[3; 48], "alice", "x")
        };
        assert!(answer(0x70, 64).is_ok());
        assert!(answer(0xff, 32).is_err());
        assert!(answer(0, 1).is_err());
    }

    /// WALLIX numérote les canaux dans l'ordre où ils sont rejoints.
    #[test]
    fn les_canaux_sont_rejoints_dans_l_ordre_annonce() {
        let sequence = ironrdp::connector::ChannelConnectionSequence::new(1003, (1004..1030).collect());
        assert_eq!(sequence.channel_ids, Some((1003..1030).collect::<Vec<_>>()));
    }

    /// WALLIX remplit ce message, aujourd'hui sans usage, avec d'anciennes données.
    #[test]
    fn l_ancien_message_de_polices_n_arrete_pas_la_connexion() {
        use ironrdp::pdu::rdp::finalization_messages::FontPdu;
        let bytes = [0xff, 0x02, 0xb6, 0x00, 0x28, 0x00, 0x00, 0x00, 0x27, 0x00];
        assert!(ironrdp::core::decode::<FontPdu>(&bytes).is_ok());
    }

    #[test]
    fn la_taille_convient_au_serveur() {
        let size = adjusted(Size { columns: 1023, rows: 100 });
        assert_eq!((size.width, size.height), (1022, 200));
        assert!(!fits(Size { columns: 80, rows: 24 }));
    }

    #[test]
    fn le_mot_de_passe_ne_sort_pas_dans_les_journaux() {
        let config =
            config("alice", "tres-secret", DesktopSize { width: 800, height: 600 }, Layout::default());
        assert!(!format!("{config:?}").contains("tres-secret"));
    }
}
