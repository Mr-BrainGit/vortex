//! Presse-papiers partagé avec le serveur : du texte seulement, jamais de fichier. Celui de cet ordinateur
//! n'est proposé que lorsque l'écran a le clavier, ou à la demande de l'utilisateur.

use ironrdp::cliprdr::backend::CliprdrBackend;
use ironrdp::cliprdr::pdu::{
    ClipboardFormat, ClipboardFormatId, ClipboardGeneralCapabilityFlags, FileContentsRequest,
    FileContentsResponse, FormatDataRequest, FormatDataResponse, LockDataId,
};
use tokio::sync::mpsc::UnboundedSender;

const MAX_MESSAGE: usize = 4 * 1024 * 1024;

pub const TEXT: ClipboardFormatId = ClipboardFormatId::CF_UNICODETEXT;

#[derive(Debug)]
pub enum Note {
    /// Le serveur attend la liste de ce qui est proposé, même vide.
    ListWanted,
    /// Les échanges sont ouverts.
    Ready,
    /// Ce qui était proposé est refusé.
    Refused,
    Accepted,
    /// Du texte a été copié sur le serveur.
    TextAvailable,
    /// Le serveur colle le texte proposé.
    TextWanted(ClipboardFormatId),
    Text(String),
    /// Le serveur ne donne pas le texte demandé.
    NotGiven,
}

#[derive(Debug)]
pub struct Board(pub UnboundedSender<Note>);

ironrdp::core::impl_as_any!(Board);

impl Board {
    fn note(&self, note: Note) {
        let _ = self.0.send(note);
    }
}

impl CliprdrBackend for Board {
    fn max_message_size(&self) -> Option<usize> {
        Some(MAX_MESSAGE)
    }

    /// Ne sert qu'aux fichiers, que Vortex n'annonce pas.
    fn temporary_directory(&self) -> &str {
        ""
    }

    fn client_capabilities(&self) -> ClipboardGeneralCapabilityFlags {
        ClipboardGeneralCapabilityFlags::empty()
    }

    fn on_ready(&mut self) {
        self.note(Note::Ready);
    }

    fn on_format_list_response(&mut self, accepted: bool) {
        self.note(if accepted { Note::Accepted } else { Note::Refused });
    }

    fn on_request_format_list(&mut self) {
        self.note(Note::ListWanted);
    }

    fn on_process_negotiated_capabilities(&mut self, _: ClipboardGeneralCapabilityFlags) {}

    fn on_remote_copy(&mut self, formats: &[ClipboardFormat]) {
        if formats.iter().any(|format| format.id == TEXT) {
            self.note(Note::TextAvailable);
        }
    }

    fn on_format_data_request(&mut self, request: FormatDataRequest) {
        self.note(Note::TextWanted(request.format));
    }

    fn on_format_data_response(&mut self, response: FormatDataResponse<'_>) {
        if response.is_error() {
            self.note(Note::NotGiven);
        } else if let Ok(text) = response.to_unicode_string() {
            self.note(Note::Text(text.replace("\r\n", "\n")));
        }
    }

    fn on_file_contents_request(&mut self, _: FileContentsRequest) {}
    fn on_file_contents_response(&mut self, _: FileContentsResponse<'_>) {}
    fn on_lock(&mut self, _: LockDataId) {}
    fn on_unlock(&mut self, _: LockDataId) {}
}
