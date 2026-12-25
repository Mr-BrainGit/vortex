//! Terminaux sans SSH : Telnet et port série. Rien n'y est chiffré, sauf derrière un bastion SSH.

pub mod serial;
mod telnet;
mod terminal;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::ssh::dialogue::Sink;
use crate::ssh::dialogue::{Connected, Dialogue, Step, Stop};
use crate::ssh::{self, Backlog, Context, End, Input, Link, Stream, TerminalOptions};
use crate::storage::{Protocol, Route};

pub use terminal::Breaks;

/// Liaison ouverte, avant tout échange.
pub struct Plain {
    pub info: Connected,
    line: Line,
    /// La connexion au bastion doit vivre aussi longtemps que la liaison.
    _bastion: Option<Link>,
}

enum Line {
    Telnet(Box<dyn Stream>),
    Serial(tokio_serial::SerialStream),
}

impl Plain {
    pub async fn run(
        self,
        options: TerminalOptions<'_>,
        input: Input,
        breaks: &Breaks,
        backlog: &Backlog,
        sink: &dyn Sink,
    ) -> AppResult<End> {
        terminal::run(self.line, options, input, breaks, backlog, sink).await
    }
}

pub async fn open(context: &Context, route: &Route, dialogue: &Dialogue) -> Result<Plain, Stop> {
    let target = route.hops.last().ok_or_else(|| AppError::invalid("Cette connexion n'a pas de serveur."))?;
    if route.protocol == Protocol::Serial {
        dialogue.step(&target.name, Step::Connecting);
        let port = serial::open(&target.host, &route.serial)?;
        let info = Connected { address: Some(target.host.clone()), ..Connected::default() };
        return Ok(Plain { info, line: Line::Serial(port), _bastion: None });
    }
    telnet_allowed(context)?;
    let reached = ssh::reach(context, route, dialogue, None).await?;
    let info = Connected { address: reached.address, via: reached.via, ..Connected::default() };
    Ok(Plain { info, line: Line::Telnet(reached.stream), _bastion: reached.bastion })
}

/// Telnet est coupé tant que l'utilisateur ne l'a pas autorisé dans les réglages.
fn telnet_allowed(context: &Context) -> AppResult<()> {
    if context.database.settings()?.telnet_enabled {
        return Ok(());
    }
    Err(AppError::new(ErrorCode::InvalidInput, "Telnet est désactivé.")
        .action("Il envoie tout en clair, mots de passe compris. Vous pouvez l'autoriser dans Réglages."))
}
