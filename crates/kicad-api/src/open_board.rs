//! One board that is open in KiCad.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{bail, ensure, Context, Result};
use base64::prelude::{Engine, BASE64_STANDARD};
use pcbcraft_application::ports::{Copper, Edit, OpenBoard, Original, Part};
use protobuf::well_known_types::any::Any;
use protobuf::well_known_types::empty::Empty;
use protobuf::{Message, MessageField};

use crate::copper::{copper_of, id_of, item_of};
use crate::footprint::{moved, part_of};
use crate::messages::base_commands::Ping;
use crate::messages::base_types::{DocumentSpecifier, ItemHeader};
use crate::messages::board_commands::{
    FlipItems, FlipItemsResponse, GetNets, NetsResponse, RefillZones,
};
use crate::messages::board_types::{Arc as TrackArc, FootprintInstance, Track, Via};
use crate::messages::editor_commands::{
    BeginCommit, BeginCommitResponse, CommitAction, CreateItems, CreateItemsResponse, DeleteItems,
    DeleteItemsResponse, EndCommit, EndCommitResponse, GetItems, GetItemsById, GetItemsResponse,
    ItemDeletionStatus, ItemStatus, ItemStatusCode, RunAction, RunActionResponse, RunActionStatus,
    SaveDocumentToString, SavedDocumentResponse, UpdateItems, UpdateItemsResponse,
};
use crate::messages::enums::KiCadObjectType;
use crate::messages::envelope::ApiStatusCode;
use crate::messages::project_commands::SaveDocument;
use crate::session::{ApiError, Session};

/// Writing a large board as text or ending a large commit takes KiCad under a
/// second when it is idle.
const WORK_WAIT: Duration = Duration::from_secs(60);
/// Zones took 8 seconds on a board with 2300 tracks and vias.
const FILL_WAIT: Duration = Duration::from_secs(600);

/// Holds one connection, because a commit belongs to the client that began it.
pub(crate) struct LiveBoard {
    pub session: Session,
    pub document: DocumentSpecifier,
}

impl OpenBoard for LiveBoard {
    fn cli(&mut self) -> Option<PathBuf> {
        self.session.cli()
    }

    fn text(&mut self) -> Result<String> {
        let mut ask = SaveDocumentToString::new();
        ask.document = Some(self.document.clone()).into();
        let answer: SavedDocumentResponse = self.session.call_within(&ask, WORK_WAIT)?;
        Ok(answer.contents)
    }

    fn nets(&mut self) -> Result<Vec<String>> {
        let mut ask = GetNets::new();
        ask.board = Some(self.document.clone()).into();
        let answer: NetsResponse = self.session.call(&ask)?;
        Ok(answer.nets.into_iter().map(|net| net.name).collect())
    }

    fn copper(&mut self) -> Result<Vec<Copper>> {
        let kinds = [KiCadObjectType::KOT_PCB_TRACE, KiCadObjectType::KOT_PCB_VIA];
        let items = self.items(&kinds)?;
        Ok(items.iter().filter_map(copper_of).collect())
    }

    fn parts(&mut self) -> Result<Vec<Part>> {
        let items = self.items(&[KiCadObjectType::KOT_PCB_FOOTPRINT])?;
        Ok(items.iter().filter_map(part_of).collect())
    }

    fn originals(&mut self, ids: &[String]) -> Result<Vec<Original>> {
        self.items_with(ids)?
            .iter()
            .map(|item| {
                Ok(Original {
                    id: id_in(item).context("KiCad sent an item that is no copper and no part")?,
                    data: BASE64_STANDARD.encode(item.write_to_bytes()?),
                })
            })
            .collect()
    }

    fn altered(&mut self, originals: &[Original]) -> Result<Vec<String>> {
        let ids: Vec<String> = originals.iter().map(|one| one.id.clone()).collect();
        let now = self.items_with(&ids)?;
        let mut altered = Vec::new();
        for original in originals {
            let item = item_from(original)?;
            if !now.iter().any(|other| same(&item, other)) {
                altered.push(original.id.clone());
            }
        }
        Ok(altered)
    }

    fn change(&mut self, name: &str, edits: &[Edit]) -> Result<()> {
        let turned = self.turned_over(edits)?;
        self.commit(name, CommitAction::CMA_COMMIT, |board| {
            board.make(edits, &turned)
        })
    }

    fn undo(&mut self) -> Result<()> {
        let mut ask = RunAction::new();
        ask.action = "common.Interactive.undo".into();
        let answer: RunActionResponse = self.session.call_within(&ask, WORK_WAIT)?;
        ensure!(
            answer.status == RunActionStatus::RAS_OK.into(),
            "KiCad did not undo the change"
        );
        Ok(())
    }

    fn refill_zones(&mut self) -> Result<()> {
        let mut ask = RefillZones::new();
        ask.board = Some(self.document.clone()).into();
        self.session.call::<Empty>(&ask)?;
        // KiCad answers before it starts, and answers nothing else until the
        // zones are filled.
        self.session.call_within::<Empty>(&Ping::new(), FILL_WAIT)?;
        Ok(())
    }

    fn save(&mut self) -> Result<()> {
        let mut ask = SaveDocument::new();
        ask.document = Some(self.document.clone()).into();
        self.session.call_within::<Empty>(&ask, WORK_WAIT)?;
        Ok(())
    }
}

impl LiveBoard {
    fn header(&self) -> MessageField<ItemHeader> {
        let mut header = ItemHeader::new();
        header.document = Some(self.document.clone()).into();
        Some(header).into()
    }

    fn items(&mut self, kinds: &[KiCadObjectType]) -> Result<Vec<Any>> {
        let mut ask = GetItems::new();
        ask.header = self.header();
        ask.types = kinds.iter().map(|kind| (*kind).into()).collect();
        let answer: GetItemsResponse = self.session.call_within(&ask, WORK_WAIT)?;
        Ok(answer.items)
    }

    fn items_with(&mut self, ids: &[String]) -> Result<Vec<Any>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut ask = GetItemsById::new();
        ask.header = self.header();
        ask.items = ids.iter().map(|id| id_of(id)).collect();
        match self.session.call_within(&ask, WORK_WAIT) {
            Ok(GetItemsResponse { items, .. }) => Ok(items),
            // Its answer when it has none of them.
            Err(ApiError::Refused {
                code: ApiStatusCode::AS_BAD_REQUEST,
                ..
            }) => Ok(Vec::new()),
            Err(err) => Err(err.into()),
        }
    }

    /// Do `work` in a commit and end that with `action`. It is dropped when
    /// the work fails.
    fn commit<T>(
        &mut self,
        name: &str,
        action: CommitAction,
        work: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let mut begin = BeginCommit::new();
        begin.header = self.header();
        let begun: BeginCommitResponse = self.session.call(&begin)?;
        let done = work(self);

        let mut end = EndCommit::new();
        end.id = begun.id;
        end.header = self.header();
        end.message = name.into();
        end.action = match done {
            Ok(_) => action.into(),
            Err(_) => CommitAction::CMA_DROP.into(),
        };
        let ended = self
            .session
            .call_within::<EndCommitResponse>(&end, WORK_WAIT);
        let done = done?;
        ended?;
        Ok(done)
    }

    /// The footprints that go to the other face, as KiCad turns them over.
    ///
    /// KiCad's undo breaks when one commit turns a footprint over and changes
    /// it as well. So this commit is dropped, and the footprints go into the
    /// real one as KiCad answered here.
    fn turned_over(&mut self, edits: &[Edit]) -> Result<Vec<Any>> {
        let mut flip = FlipItems::new();
        for edit in edits {
            if let Edit::Move(motion) = edit {
                flip.items.extend(motion.flip.then(|| id_of(&motion.id)));
            }
        }
        if flip.items.is_empty() {
            return Ok(Vec::new());
        }
        flip.header = self.header();
        self.commit("", CommitAction::CMA_DROP, |board| {
            let answer: FlipItemsResponse = board.session.call_within(&flip, WORK_WAIT)?;
            let results = answer.flipped_items.iter().map(|one| &*one.status);
            accepted(flip.items.len(), results)?;
            let items = answer.flipped_items.into_iter();
            Ok(items.filter_map(|one| one.item.into_option()).collect())
        })
    }

    /// Put the edits into the commit that was begun. KiCad answers for each
    /// one apart, and one that it refuses spoils all.
    fn make(&mut self, edits: &[Edit], turned: &[Any]) -> Result<()> {
        let mut create = CreateItems::new();
        let mut update = UpdateItems::new();
        let mut delete = DeleteItems::new();
        for edit in edits {
            match edit {
                Edit::Add { copper, free } => create.items.push(item_of(copper, *free)?),
                // What takes a zone back exactly was never tried with KiCad.
                Edit::AddZone { .. } => bail!("zones are only added to a board file"),
                Edit::Delete(id) => delete.item_ids.push(id_of(id)),
                Edit::Move(motion) => {
                    let now = if motion.flip {
                        turned.to_vec()
                    } else {
                        self.items_with(std::slice::from_ref(&motion.id))?
                    };
                    let part = now
                        .iter()
                        .find(|item| id_in(item).as_ref() == Some(&motion.id))
                        .context("KiCad does not have the footprint")?;
                    update.items.push(moved(part, motion.at, motion.rotation)?);
                }
                Edit::Restore(original) => {
                    let item = item_from(original)?;
                    // A moved footprint is still there, deleted copper is not.
                    if item.is::<FootprintInstance>() {
                        update.items.push(item);
                    } else {
                        create.items.push(item);
                    }
                }
            }
        }
        if !update.items.is_empty() {
            update.header = self.header();
            let answer: UpdateItemsResponse = self.session.call_within(&update, WORK_WAIT)?;
            let results = answer.updated_items.iter().map(|one| &*one.status);
            accepted(update.items.len(), results)?;
        }
        if !create.items.is_empty() {
            create.header = self.header();
            let answer: CreateItemsResponse = self.session.call_within(&create, WORK_WAIT)?;
            let results = answer.created_items.iter().map(|one| &*one.status);
            accepted(create.items.len(), results)?;
        }
        if !delete.item_ids.is_empty() {
            delete.header = self.header();
            let answer: DeleteItemsResponse = self.session.call_within(&delete, WORK_WAIT)?;
            let gone = answer
                .deleted_items
                .iter()
                .filter(|one| one.status == ItemDeletionStatus::IDS_OK.into());
            ensure!(
                gone.count() == delete.item_ids.len(),
                "KiCad does not have every item that was to be deleted"
            );
        }
        Ok(())
    }
}

/// The id of a footprint, a track, or a via.
fn id_in(item: &Any) -> Option<String> {
    let id = |item: &Any| {
        if let Some(part) = item.unpack::<FootprintInstance>()? {
            return Ok(Some(part.id));
        }
        if let Some(track) = item.unpack::<Track>()? {
            return Ok(Some(track.id));
        }
        if let Some(arc) = item.unpack::<TrackArc>()? {
            return Ok(Some(arc.id));
        }
        Ok::<_, protobuf::Error>(item.unpack::<Via>()?.map(|via| via.id))
    };
    Some(id(item).ok()??.value.clone())
}

fn item_from(original: &Original) -> Result<Any> {
    let bytes = BASE64_STANDARD
        .decode(&original.data)
        .context("the record of the change is damaged")?;
    Ok(Any::parse_from_bytes(&bytes)?)
}

/// The bytes of one footprint can differ from one answer to the next: KiCad
/// writes the fields of its variants in any order.
fn same(one: &Any, other: &Any) -> bool {
    one.type_url == other.type_url
        && (one.value == other.value
            || one
                .unpack::<FootprintInstance>()
                .is_ok_and(|part| part.is_some() && other.unpack().is_ok_and(|same| same == part)))
}

fn accepted<'a>(sent: usize, results: impl Iterator<Item = &'a ItemStatus>) -> Result<()> {
    let mut answered = 0;
    for status in results {
        ensure!(
            status.code == ItemStatusCode::ISC_OK.into(),
            "KiCad refused an item: {} ({:?})",
            status.error_message,
            status.code.enum_value_or_default()
        );
        answered += 1;
    }
    ensure!(
        answered == sent,
        "KiCad answered for {answered} of {sent} items"
    );
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    use pcbcraft_application::ports::{BoardEditor, Form, Motion};
    use protobuf::well_known_types::any::Any;

    use super::*;
    use crate::fake::{answer, serve, Answer};
    use crate::messages::base_types::DocumentType;
    use crate::messages::board_commands::ItemFlipResult;
    use crate::messages::board_types::{BoardLayer, Net};
    use crate::messages::editor_commands::{
        GetOpenDocuments, GetOpenDocumentsResponse, ItemCreationResult, ItemDeletionResult,
        ItemUpdateResult,
    };
    use crate::messages::envelope::{ApiRequest, ApiStatusCode};
    use crate::KicadApi;

    /// As much of pcbnew as changes need: items appear when a commit ends.
    #[derive(Default)]
    struct Pcbnew {
        items: Vec<Any>,
        /// The items before the last commit.
        before: Vec<Any>,
        /// What the open commit adds and deletes.
        staged: (Vec<Any>, Vec<String>),
        /// What it was asked for, in order.
        log: Vec<String>,
    }

    impl Pcbnew {
        fn reply(&mut self, request: &ApiRequest) -> Answer {
            let message = &request.message;
            if message.is::<GetOpenDocuments>() {
                let mut document = DocumentSpecifier::new();
                document.type_ = DocumentType::DOCTYPE_PCB.into();
                document.set_board_filename("radio.kicad_pcb".into());
                document.project.mut_or_insert_default().path = "/boards".into();
                let mut open = GetOpenDocumentsResponse::new();
                open.documents = vec![document];
                return answer(&open);
            }
            if message.is::<GetNets>() {
                let mut nets = NetsResponse::new();
                for name in ["", "GND"] {
                    let mut net = Net::new();
                    net.name = name.into();
                    nets.nets.push(net);
                }
                return answer(&nets);
            }
            if message.is::<GetItems>() {
                let mut items = GetItemsResponse::new();
                items.items.clone_from(&self.items);
                return answer(&items);
            }
            if let Some(ask) = message.unpack::<GetItemsById>().unwrap() {
                let mut items = GetItemsResponse::new();
                items.items.clone_from(&self.items);
                items
                    .items
                    .retain(|one| ask.items.contains(&id_of(&known(one))));
                if items.items.is_empty() {
                    return Err((ApiStatusCode::AS_BAD_REQUEST, "none were found"));
                }
                return answer(&items);
            }
            if let Some(ask) = message.unpack::<RunAction>().unwrap() {
                self.log.push(ask.action);
                self.items = std::mem::take(&mut self.before);
                let mut done = RunActionResponse::new();
                done.status = RunActionStatus::RAS_OK.into();
                return answer(&done);
            }
            if let Some(ask) = message.unpack::<UpdateItems>().unwrap() {
                self.log.push(format!("update {}", ask.items.len()));
                let mut done = UpdateItemsResponse::new();
                for item in ask.items {
                    let mut result = ItemUpdateResult::new();
                    let status = result.status.mut_or_insert_default();
                    status.code = ItemStatusCode::ISC_OK.into();
                    self.staged.1.push(known(&item));
                    self.staged.0.push(item);
                    done.updated_items.push(result);
                }
                return answer(&done);
            }
            if let Some(ask) = message.unpack::<FlipItems>().unwrap() {
                self.log.push(format!("flip {}", ask.items.len()));
                let mut done = FlipItemsResponse::new();
                for id in ask.items {
                    let mut result = ItemFlipResult::new();
                    let status = result.status.mut_or_insert_default();
                    status.code = ItemStatusCode::ISC_NONEXISTENT.into();
                    status.error_message = format!("{} does not exist", id.value);
                    if let Some(item) = self.items.iter().find(|one| known(one) == id.value) {
                        status.code = ItemStatusCode::ISC_OK.into();
                        let mut part = item.unpack::<FootprintInstance>().unwrap().unwrap();
                        part.layer = BoardLayer::BL_B_Cu.into();
                        let turn = part.orientation.mut_or_insert_default();
                        turn.value_degrees = -turn.value_degrees;
                        result.item = Some(Any::pack(&part).unwrap()).into();
                    }
                    done.flipped_items.push(result);
                }
                return answer(&done);
            }
            if message.is::<BeginCommit>() {
                self.log.push("begin".into());
                return answer(&BeginCommitResponse::new());
            }
            if let Some(ask) = message.unpack::<CreateItems>().unwrap() {
                self.log.push(format!("create {}", ask.items.len()));
                let mut made = CreateItemsResponse::new();
                for item in ask.items {
                    let mut result = ItemCreationResult::new();
                    let status = result.status.mut_or_insert_default();
                    status.code = ItemStatusCode::ISC_OK.into();
                    if self.has(&known(&item)) {
                        status.code = ItemStatusCode::ISC_EXISTING.into();
                        status.error_message = "already exists".into();
                    }
                    self.staged.0.push(item);
                    made.created_items.push(result);
                }
                return answer(&made);
            }
            if let Some(ask) = message.unpack::<DeleteItems>().unwrap() {
                self.log.push(format!("delete {}", ask.item_ids.len()));
                let mut gone = DeleteItemsResponse::new();
                for id in ask.item_ids {
                    let mut result = ItemDeletionResult::new();
                    result.status = if self.has(&id.value) {
                        ItemDeletionStatus::IDS_OK.into()
                    } else {
                        ItemDeletionStatus::IDS_NONEXISTENT.into()
                    };
                    gone.deleted_items.push(result);
                    self.staged.1.push(id.value);
                }
                return answer(&gone);
            }
            if let Some(ask) = message.unpack::<EndCommit>().unwrap() {
                let (new, gone) = std::mem::take(&mut self.staged);
                if ask.action == CommitAction::CMA_DROP.into() {
                    self.log.push("drop".into());
                } else {
                    self.log.push(format!("commit {}", ask.message));
                    self.before.clone_from(&self.items);
                    self.items.retain(|one| !gone.contains(&known(one)));
                    self.items.extend(new);
                }
                return answer(&EndCommitResponse::new());
            }
            for (known, name) in [
                (message.is::<RefillZones>(), "refill"),
                (message.is::<Ping>(), "ping"),
                (message.is::<SaveDocument>(), "save"),
            ] {
                if known {
                    self.log.push(name.into());
                    return answer(&Empty::new());
                }
            }
            Err((ApiStatusCode::AS_UNHANDLED, "no handler available"))
        }

        fn has(&self, id: &str) -> bool {
            self.items.iter().any(|one| known(one) == id)
        }
    }

    fn known(item: &Any) -> String {
        id_in(item).unwrap()
    }

    fn open() -> (Arc<Mutex<Pcbnew>>, Box<dyn OpenBoard>) {
        let kicad = Arc::new(Mutex::new(Pcbnew::default()));
        let served = Arc::clone(&kicad);
        let socket = serve(move |request| served.lock().unwrap().reply(request));
        let board = Path::new("/boards/radio.kicad_pcb");
        let open = KicadApi::at(vec![socket]).open(board).unwrap();
        (kicad, open)
    }

    fn track(id: &str, layer: &str) -> Copper {
        Copper {
            id: id.into(),
            net: "GND".into(),
            form: Form::Track {
                layer: layer.into(),
                width: 200_000,
                ends: [[0, 0], [1_000_000, 0]],
            },
        }
    }

    fn added(copper: Copper) -> Edit {
        Edit::Add {
            copper,
            free: false,
        }
    }

    #[test]
    fn every_edit_goes_into_one_commit() {
        let (kicad, mut board) = open();
        let log = || std::mem::take(&mut kicad.lock().unwrap().log);
        assert_eq!(board.nets().unwrap(), ["", "GND"]);
        let new = [track("a", "F.Cu"), track("b", "B.Cu")];
        board
            .change("GND: 2 tracks", &new.clone().map(added))
            .unwrap();
        assert_eq!(log(), ["begin", "create 2", "commit GND: 2 tracks"]);
        assert_eq!(board.copper().unwrap(), new);

        let edits = [Edit::Delete("a".into()), added(track("c", "F.Cu"))];
        board.change("GND", &edits).unwrap();
        assert_eq!(log(), ["begin", "create 1", "delete 1", "commit GND"]);
        let ids: Vec<String> = board
            .copper()
            .unwrap()
            .into_iter()
            .map(|one| one.id)
            .collect();
        assert_eq!(ids, ["b", "c"]);

        board.refill_zones().unwrap();
        board.save().unwrap();
        assert_eq!(log(), ["refill", "ping", "save"], "waits for the zones");
        assert_eq!(board.cli(), None, "KiCad did not say where it is");
    }

    #[test]
    fn one_refused_edit_drops_the_commit() {
        let (kicad, mut board) = open();
        let add = |id: &str, layer: &str| added(track(id, layer));
        board.change("GND", &[add("a", "F.Cu")]).unwrap();
        for (edits, reason) in [
            (vec![add("b", "F.Cu"), add("a", "F.Cu")], "already exists"),
            (vec![add("b", "F.Cu"), Edit::Delete("z".into())], "deleted"),
            (vec![add("b", "In99.Cu")], "In99.Cu"),
        ] {
            let err = board.change("GND", &edits).unwrap_err().to_string();
            assert!(err.contains(reason), "{reason}: {err}");
            assert_eq!(kicad.lock().unwrap().log.last().unwrap(), "drop");
            assert_eq!(board.copper().unwrap(), [track("a", "F.Cu")]);
        }
    }

    /// R1 with the id `r`, on the front.
    fn footprint() -> Any {
        let mut part = FootprintInstance::new();
        part.id = Some(id_of("r")).into();
        part.layer = BoardLayer::BL_F_Cu.into();
        part.orientation.mut_or_insert_default().value_degrees = 30.0;
        let name = part.reference_field.mut_or_insert_default();
        let name = name.text.mut_or_insert_default();
        name.text.mut_or_insert_default().text = "R1".into();
        Any::pack(&part).unwrap()
    }

    #[test]
    fn a_footprint_moves_and_is_put_back() {
        let (kicad, mut board) = open();
        kicad.lock().unwrap().items = vec![footprint()];
        let part = Part {
            id: "r".into(),
            reference: "R1".into(),
            locked: false,
            back: false,
        };
        assert_eq!(board.parts().unwrap(), [part]);

        let ids = ["r".to_string(), "gone".to_string()];
        let home = board.originals(&ids).unwrap();
        assert_eq!(home.len(), 1, "what is not there is left out");
        assert!(board.originals(&ids[1..]).unwrap().is_empty());
        assert!(board.altered(&home).unwrap().is_empty());
        let motion = Motion {
            id: "r".into(),
            at: [5, 6],
            rotation: 90.0,
            flip: false,
        };
        // It can go into one commit with copper.
        let edits = [Edit::Move(motion.clone()), added(track("a", "F.Cu"))];
        board.change("R1", &edits).unwrap();
        let log = std::mem::take(&mut kicad.lock().unwrap().log);
        assert_eq!(log, ["begin", "update 1", "create 1", "commit R1"]);
        assert_eq!(board.altered(&home).unwrap(), ["r"]);
        let there = kicad.lock().unwrap().items[0].unpack::<FootprintInstance>();
        assert_eq!(there.unwrap().unwrap().position.y_nm, 6);

        let edits = [Edit::Delete("a".into()), Edit::Restore(home[0].clone())];
        board.change("Take back: R1", &edits).unwrap();
        assert!(board.altered(&home).unwrap().is_empty());
        assert!(board.copper().unwrap().is_empty());

        board.change("R1", &[Edit::Move(motion.clone())]).unwrap();
        board.undo().unwrap();
        assert!(board.altered(&home).unwrap().is_empty());
        let nobody = Motion {
            id: "gone".into(),
            ..motion
        };
        let err = board.change("R9", &[Edit::Move(nobody)]).unwrap_err();
        assert!(err.to_string().contains("does not have"), "{err}");
        assert_eq!(kicad.lock().unwrap().log.last().unwrap(), "drop");
    }

    #[test]
    fn a_footprint_is_turned_over_in_a_commit_that_is_dropped() {
        let (kicad, mut board) = open();
        kicad.lock().unwrap().items = vec![footprint()];
        let home = board.originals(&["r".to_string()]).unwrap();
        let motion = Motion {
            id: "r".into(),
            at: [5, 6],
            rotation: 90.0,
            flip: true,
        };
        board.change("R1", &[Edit::Move(motion.clone())]).unwrap();
        let log = std::mem::take(&mut kicad.lock().unwrap().log);
        assert_eq!(
            log,
            ["begin", "flip 1", "drop", "begin", "update 1", "commit R1"]
        );
        assert!(board.parts().unwrap()[0].back);
        let there = kicad.lock().unwrap().items[0].unpack::<FootprintInstance>();
        let there = there.unwrap().unwrap();
        assert_eq!(there.orientation.value_degrees, 90.0);
        assert_eq!(there.position.y_nm, 6);
        board
            .change("Take back: R1", &[Edit::Restore(home[0].clone())])
            .unwrap();
        assert!(board.altered(&home).unwrap().is_empty());

        let nobody = Motion {
            id: "gone".into(),
            ..motion
        };
        kicad.lock().unwrap().log.clear();
        let err = board.change("R9", &[Edit::Move(nobody)]).unwrap_err();
        assert!(err.to_string().contains("gone does not exist"), "{err}");
        let log = std::mem::take(&mut kicad.lock().unwrap().log);
        assert_eq!(log, ["begin", "flip 1", "drop"], "nothing was changed");
    }
}
