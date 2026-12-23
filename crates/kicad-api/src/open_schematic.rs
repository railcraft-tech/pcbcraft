//! A schematic that is open in KiCad 11 or later.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{bail, Result};
use pcbcraft_application::ports::{ChangedPage, SchematicEditor};
use protobuf::well_known_types::empty::Empty;

use crate::board::documents;
use crate::copper::id_of;
use crate::messages::base_types::{
    Distance, DocumentSpecifier, DocumentType, ItemHeader, SheetPath,
};
use crate::messages::editor_commands::{
    DocumentModifiedState, FocusOnItems, GetDocumentModifiedState,
    GetDocumentModifiedStateResponse, GetItemsById, GetItemsResponse, RevertDocument,
};
use crate::messages::envelope::ApiStatusCode;
use crate::session::{ApiError, Session};

/// Opening a large schematic takes KiCad a few seconds.
const READ_WAIT: Duration = Duration::from_secs(60);
/// The room around what is shown, in nanometres.
const MARGIN: i64 = 20_000_000;

/// The editor keeps the schematic open while pcbcraft writes the sheets, and
/// reads them again afterwards.
pub struct LiveSchematic {
    session: RefCell<Session>,
    /// Without a page, because pages come and go.
    document: DocumentSpecifier,
}

impl LiveSchematic {
    pub(crate) fn new(session: Session, mut document: DocumentSpecifier) -> Self {
        document.identifier = None;
        Self {
            session: RefCell::new(session),
            document,
        }
    }

    /// The `kicad-cli` that belongs to this KiCad, when it is on this computer.
    pub fn cli(&self) -> Option<PathBuf> {
        self.session.borrow_mut().cli()
    }

    /// An error says why the editor would not read the sheets again, or what it
    /// would lose by that.
    fn check(&self) -> Result<()> {
        let mut ask = GetDocumentModifiedState::new();
        ask.document = Some(self.document.clone()).into();
        let mut session = self.session.borrow_mut();
        let answer: GetDocumentModifiedStateResponse = session.call(&ask)?;
        match answer.state.enum_value_or_default() {
            DocumentModifiedState::DMS_UNMODIFIED => {}
            DocumentModifiedState::DMS_MODIFIED => bail!(
                "The schematic has changes in KiCad that are not saved. Save or undo them there \
                 first."
            ),
            DocumentModifiedState::DMS_UNKNOWN => bail!(
                "A KiCad without a window has the schematic open and does not say whether it has \
                 changes that are not saved. Stop that program first."
            ),
        }
        // It asks for nothing. While KiCad is busy it is refused, like the reading.
        let mut ask = GetItemsById::new();
        let mut header = ItemHeader::new();
        header.document = Some(self.document.clone()).into();
        ask.header = Some(header).into();
        match session.call::<GetItemsResponse>(&ask) {
            Ok(_)
            | Err(ApiError::Refused {
                code: ApiStatusCode::AS_BAD_REQUEST,
                ..
            }) => Ok(()),
            Err(err) => Err(err.into()),
        }
    }

    /// The page in the window, as the ids of the sheets that lead to it.
    fn page(&self) -> Option<String> {
        let mut session = self.session.borrow_mut();
        let open = documents(&mut session, DocumentType::DOCTYPE_SCHEMATIC).ok()?;
        let own = open.iter().find(|one| one.project == self.document.project);
        let ids = own?.sheet_path().path.iter();
        Some(ids.map(|id| format!("/{}", id.value)).collect())
    }

    fn show(&self, page: &ChangedPage) -> Result<()> {
        let mut path = SheetPath::new();
        path.path = page.path.split('/').skip(1).map(id_of).collect();
        let mut ask = FocusOnItems::new();
        let mut document = self.document.clone();
        document.set_sheet_path(path);
        ask.document = Some(document).into();
        ask.items = page.items.iter().map(|id| id_of(id)).collect();
        let mut margin = Distance::new();
        margin.value_nm = MARGIN;
        ask.margin = Some(margin).into();
        self.session.borrow_mut().call::<Empty>(&ask)?;
        Ok(())
    }
}

impl SchematicEditor for LiveSchematic {
    fn is_live(&self) -> bool {
        true
    }

    fn problem(&self, _: &Path, _: &[&str]) -> Option<String> {
        self.check().err().map(|err| format!("{err:#}"))
    }

    fn reload(&self, changed: &[ChangedPage]) -> Result<()> {
        // KiCad drops what is not saved without a question.
        self.check()?;
        let seen = self.page();
        let mut ask = RevertDocument::new();
        ask.document = Some(self.document.clone()).into();
        let mut session = self.session.borrow_mut();
        session.call_within::<Empty>(&ask, READ_WAIT)?;
        drop(session);
        // KiCad shows the main sheet now. A person sees more on the page that was
        // open, or on the one with the most changes.
        let mut pages = changed.iter();
        let page = pages.find(|page| Some(&page.path) == seen.as_ref());
        let page = page.or_else(|| changed.iter().max_by_key(|page| page.items.len()));
        // The change is there, also when this fails.
        let _ = page.map(|page| self.show(page));
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::board::KicadApi;
    use crate::fake::{answer, serve, socket_path, Answer};
    use crate::messages::base_commands::{GetVersion, GetVersionResponse};
    use crate::messages::base_types::KIID;
    use crate::messages::editor_commands::{GetOpenDocuments, GetOpenDocumentsResponse};
    use crate::messages::envelope::ApiRequest;

    /// What an editor says about itself, and what it was told.
    struct Editor {
        version: u32,
        folder: PathBuf,
        state: DocumentModifiedState,
        is_busy: bool,
        told: Vec<String>,
    }

    fn respond(editor: &mut Editor, request: &ApiRequest) -> Answer {
        let message = &request.message;
        let is_own = |document: &DocumentSpecifier| document.project.name == "radio";
        if message.is::<GetVersion>() {
            let mut version = GetVersionResponse::new();
            version.version.mut_or_insert_default().major = editor.version;
            return answer(&version);
        }
        if let Some(ask) = message.unpack::<GetOpenDocuments>().unwrap() {
            assert_eq!(ask.type_, DocumentType::DOCTYPE_SCHEMATIC.into());
            let mut document = DocumentSpecifier::new();
            document.type_ = DocumentType::DOCTYPE_SCHEMATIC.into();
            let mut path = SheetPath::new();
            path.path = ["main", "power"].map(id_of).to_vec();
            document.set_sheet_path(path);
            let project = document.project.mut_or_insert_default();
            project.name = "radio".into();
            project.path = editor.folder.display().to_string();
            let mut open = GetOpenDocumentsResponse::new();
            open.documents.push(document);
            return answer(&open);
        }
        if let Some(ask) = message.unpack::<GetDocumentModifiedState>().unwrap() {
            assert!(is_own(&ask.document) && !ask.document.has_sheet_path());
            let mut state = GetDocumentModifiedStateResponse::new();
            state.state = editor.state.into();
            return answer(&state);
        }
        if editor.is_busy {
            return Err((ApiStatusCode::AS_BUSY, "KiCad is busy"));
        }
        if message.is::<GetItemsById>() {
            return Err((ApiStatusCode::AS_BAD_REQUEST, "none of the IDs were found"));
        }
        if let Some(ask) = message.unpack::<RevertDocument>().unwrap() {
            assert!(is_own(&ask.document) && !ask.document.has_sheet_path());
            editor.told.push("read".to_string());
            return answer(&Empty::new());
        }
        let ask = message.unpack::<FocusOnItems>().unwrap().unwrap();
        let ids = |ids: &[_]| {
            let ids = ids.iter().map(|id: &KIID| id.value.clone());
            ids.collect::<Vec<_>>().join(" ")
        };
        let path = ids(&ask.document.sheet_path().path);
        editor.told.push(format!("{path}: {}", ids(&ask.items)));
        answer(&Empty::new())
    }

    #[test]
    fn an_open_schematic_is_read_again_unless_something_would_be_lost() {
        let folder = socket_path().with_extension("dir");
        std::fs::create_dir_all(&folder).unwrap();
        let main = folder.join("radio.kicad_sch");
        std::fs::write(&main, "").unwrap();
        let editor = Arc::new(Mutex::new(Editor {
            version: 11,
            folder: folder.clone(),
            state: DocumentModifiedState::DMS_UNMODIFIED,
            is_busy: false,
            told: Vec::new(),
        }));
        let own = Arc::clone(&editor);
        let socket = serve(move |request| respond(&mut own.lock().unwrap(), request));
        let api = KicadApi::at(vec![socket]);

        // KiCad 10 names what is open and answers nothing else about it.
        editor.lock().unwrap().version = 10;
        assert!(api.schematic(&main).is_none());
        editor.lock().unwrap().version = 11;
        let other = folder.join("tv.kicad_sch");
        std::fs::write(&other, "").unwrap();
        assert!(api.schematic(&other).is_none());

        let live = api.schematic(&main).unwrap();
        let told = || std::mem::take(&mut editor.lock().unwrap().told);
        assert_eq!(live.problem(&main, &[]), None);
        let page = |path: &str, items: &[&str]| ChangedPage {
            path: path.to_string(),
            items: items.iter().map(|id| id.to_string()).collect(),
        };
        // The page that the person looks at, or the one with the most changes.
        let changed = [page("/main", &["box", "line"]), page("/main/power", &["u"])];
        live.reload(&changed).unwrap();
        assert_eq!(told(), ["read", "main power: u"]);
        let changed = [page("/main/mcu", &["c"]), page("/main", &["box", "line"])];
        live.reload(&changed).unwrap();
        assert_eq!(told(), ["read", "main: box line"]);
        live.reload(&[]).unwrap();
        assert_eq!(told(), ["read"]);

        for (state, words) in [
            (DocumentModifiedState::DMS_MODIFIED, "Save or undo them"),
            (DocumentModifiedState::DMS_UNKNOWN, "without a window"),
        ] {
            editor.lock().unwrap().state = state;
            let problem = live.problem(&main, &[]).unwrap();
            assert!(problem.contains(words), "{problem}");
            assert!(live.reload(&changed).is_err());
        }
        editor.lock().unwrap().state = DocumentModifiedState::DMS_UNMODIFIED;
        editor.lock().unwrap().is_busy = true;
        let problem = live.problem(&main, &[]).unwrap();
        assert!(problem.contains("close its dialogs"), "{problem}");
        assert_eq!(told(), [""; 0]);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
