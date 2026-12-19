//! The upload of a weekly schedule: the image staged for the device, its state
//! (`schedule_upload_status`), and the answers to the device's OTA requests.

use std::sync::Arc;

use anyhow::bail;
use serde_json::{Map, Value as Json, json};

use super::super::MANUFACTURER_CODE;
use super::image::{FILE_VERSION, IMAGE_TYPE};
use crate::utils::date_now;
use crate::{
    Action, Answer, CommandKey, CommandPayload, DeviceStore, Fields, MessageType, Meta, Payload,
    RespondImpl, Responder, ZclAction, ZclMessage,
};
use model::database::DeviceRecord;
use protocol::ota::status;
use protocol::{js, types::Ieee};

const STORE: &str = "w600WeeklyScheduleUpload";
const TIMER: &str = "w600_weekly_schedule_upload";
/// How long the device may take between two requests
const TTL_MS: u64 = 5 * 60 * 1000;
/// ZCL `INVALID_IMAGE`
const INVALID_IMAGE: u8 = 0x96;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Status {
    #[default]
    Idle,
    Staged,
    InProgress,
    Success,
    Failed,
}

impl Status {
    pub(super) const ALL: [Self; 5] = [
        Self::Idle,
        Self::Staged,
        Self::InProgress,
        Self::Success,
        Self::Failed,
    ];

    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Staged => "staged",
            Self::InProgress => "in_progress",
            Self::Success => "success",
            Self::Failed => "failed",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Operation {
    #[default]
    Save,
    Clear,
}

impl Operation {
    /// `describeW600WeeklyScheduleOperation`
    pub(super) fn describe(self) -> &'static str {
        match self {
            Self::Save => "save schedule upload",
            Self::Clear => "clear schedule upload",
        }
    }
}

/// The image the device is to download.
#[derive(Clone)]
struct Stage {
    id: u64,
    image: Arc<[u8]>,
    operation: Operation,
    last_activity: u64,
}

/// herdsman's `w600WeeklyScheduleOtaStage` and `w600WeeklyScheduleUploadState`.
#[derive(Default)]
struct Upload {
    stage: Option<Stage>,
    /// Counts the stages
    last_id: u64,
    status: Status,
    operation: Operation,
    error: String,
}

impl Upload {
    fn set(&mut self, status: Status, error: &str) {
        self.status = status;
        self.error = error.into();
    }

    /// `failW600WeeklyScheduleUpload`, for the log.
    fn fail(&mut self, ieee: Ieee, error: &str) {
        self.stage = None;
        tracing::warn!(
            "W600 {} failed for {ieee}: {error}",
            self.operation.describe()
        );
        self.set(Status::Failed, error);
    }

    /// `getActiveW600WeeklyScheduleOtaStage`
    fn active(&mut self, ieee: Ieee) -> Option<Stage> {
        let stage = self.stage.clone()?;
        if date_now().saturating_sub(stage.last_activity) > TTL_MS {
            self.fail(
                ieee,
                "Weekly schedule OTA stage expired before the transfer completed",
            );
            return None;
        }
        Some(stage)
    }
}

fn with<R>(device: &DeviceRecord, store: &DeviceStore, f: impl FnOnce(&mut Upload) -> R) -> R {
    store.with(device.ieee_addr, STORE, f)
}

fn payload(status: Status) -> Payload {
    Payload::from_iter([("schedule_upload_status".into(), json!(status.as_str()))])
}

/// `getW600WeeklyScheduleUploadStatePayload`
pub(super) fn state(device: &DeviceRecord, store: &DeviceStore) -> Payload {
    payload(with(device, store, |u| u.status))
}

fn cancel_timer() -> Action {
    Action::CancelTimers { key: TIMER.into() }
}

/// `armW600WeeklyScheduleUploadTimeout`
fn arm_timer(id: u64) -> [Action; 2] {
    let expire = Action::for_device(move |device, store, _| {
        let failed = with(device, store, |u| {
            let same = u.stage.as_ref().is_some_and(|s| s.id == id);
            if same {
                u.fail(
                    device.ieee_addr,
                    "Timed out waiting for the device to finish the weekly schedule OTA transfer",
                );
            }
            same
        });
        let failed = failed.then(|| Action::PublishState(payload(Status::Failed)));
        failed.into_iter().collect()
    });
    let timer = Action::Timer {
        key: TIMER.into(),
        ms: TTL_MS,
        action: Box::new(expire),
    };
    [cancel_timer(), timer]
}

/// Fails the upload and publishes it.
fn fail(device: &DeviceRecord, store: &DeviceStore, error: &str) -> Vec<Action> {
    with(device, store, |u| u.fail(device.ieee_addr, error));
    vec![
        cancel_timer(),
        Action::PublishState(payload(Status::Failed)),
    ]
}

/// `ensureNoActiveW600WeeklyScheduleUpload`
pub(super) fn ensure_none(meta: &Meta) -> anyhow::Result<()> {
    let (device, store) = (meta.device, meta.store);
    let active = with(device, store, |u| {
        u.active(device.ieee_addr).map(|s| (u.status, s.operation))
    });
    if let Some((status, operation)) = active {
        bail!(
            "A weekly schedule upload is already active ({}) for {}. Wait for it to finish before \
             starting another save or clear.",
            status.as_str(),
            operation.describe()
        );
    }
    Ok(())
}

/// `stageW600WeeklyScheduleUpload`, and the notification that makes the device ask for the
/// image.
pub(super) fn stage(meta: &Meta, image: Vec<u8>, operation: Operation) -> Vec<Action> {
    let id = with(meta.device, meta.store, |u| {
        u.last_id += 1;
        u.stage = Some(Stage {
            id: u.last_id,
            image: image.into(),
            operation,
            last_activity: date_now(),
        });
        u.operation = operation;
        u.set(Status::Staged, "");
        u.last_id
    });
    let mut actions = arm_timer(id).to_vec();
    actions.push(Action::Try {
        actions: vec![notify()],
        fallback: vec![
            Action::computed(|cx| {
                // the error isn't known here, the rethrown one is logged
                fail(cx.meta.device, cx.meta.store, "Failed to send imageNotify")
            }),
            Action::rethrow(),
        ],
    });
    actions
}

fn notify() -> Action {
    let params = json!({"payloadType": 0, "queryJitter": 48});
    Action::WithOptions {
        options: crate::ZclOptions::send_policy(protocol::zcl::SendPolicy::Immediate),
        action: Box::new(response("imageNotify", params, None)),
    }
}

/// `endpoint.commandResponse("genOta", command, params, undefined, tsn)`
fn response(command: &str, params: Json, tsn: Option<u8>) -> ZclAction {
    let params = match params {
        Json::Object(params) => params,
        _ => Map::new(),
    };
    ZclAction::Response {
        endpoint: None,
        cluster: "genOta".into(),
        answer: Answer::Command {
            command: CommandKey::Name(command.into()),
            payload: CommandPayload::Params(params),
            tsn,
        },
    }
}

fn answer(msg: &ZclMessage, command: &str, params: Json) -> Action {
    response(command, params, Some(msg.tsn))
        .endpoint(msg.endpoint)
        .into()
}

/// `params` of a response naming the image.
fn of_image(mut params: Json) -> Json {
    params["manufacturerCode"] = json!(MANUFACTURER_CODE);
    params["imageType"] = json!(IMAGE_TYPE);
    params["fileVersion"] = json!(FILE_VERSION);
    params
}

/// `matchesW600WeeklyScheduleOtaRequest`
fn matches(msg: &ZclMessage, with_version: bool) -> bool {
    let is = |key: &str, value: u32| msg.data.get_f64(key) == Some(value.into());
    is("manufacturerCode", MANUFACTURER_CODE.into())
        && is("imageType", IMAGE_TYPE.into())
        && (!with_version || is("fileVersion", FILE_VERSION))
}

/// `markW600WeeklyScheduleUploadStarted`
fn started(meta: &Meta, stage: &Stage) -> Vec<Action> {
    let ieee = meta.device.ieee_addr;
    let publish = with(meta.device, meta.store, |u| {
        if let Some(stage) = &mut u.stage {
            stage.last_activity = date_now();
        }
        let first = u.status != Status::InProgress || !u.error.is_empty();
        u.operation = stage.operation;
        u.set(Status::InProgress, "");
        first
    });
    let mut actions = arm_timer(stage.id).to_vec();
    if publish {
        tracing::info!(
            "W600 {} started for {ieee}; image size {} bytes",
            stage.operation.describe(),
            stage.image.len()
        );
        actions.push(Action::PublishState(payload(Status::InProgress)));
    }
    actions
}

/// `commandQueryNextImageRequest`
fn on_query(msg: &ZclMessage, meta: &Meta, stage: &Stage) -> Vec<Action> {
    const COMMAND: &str = "queryNextImageResponse";
    if !matches(msg, false) {
        let params = json!({"status": status::NO_IMAGE_AVAILABLE});
        return vec![answer(msg, COMMAND, params)];
    }
    let mut actions = started(meta, stage);
    let params = json!({"status": status::SUCCESS, "imageSize": stage.image.len()});
    actions.push(answer(msg, COMMAND, of_image(params)));
    actions
}

/// `commandImageBlockRequest`
fn on_block(msg: &ZclMessage, meta: &Meta, stage: &Stage) -> Vec<Action> {
    const COMMAND: &str = "imageBlockResponse";
    if !matches(msg, true) {
        let params = json!({"status": INVALID_IMAGE});
        return vec![answer(msg, COMMAND, params)];
    }
    let mut actions = started(meta, stage);
    let number = |key: &str| usize::try_from(msg.data.get_u64(key)?).ok();
    let block = number("fileOffset").zip(number("maximumDataSize").filter(|size| *size > 0));
    let rest = block.and_then(|(offset, size)| {
        let rest = stage.image.get(offset..).filter(|rest| !rest.is_empty())?;
        Some((offset, &rest[..size.min(rest.len())]))
    });
    let Some((offset, data)) = rest else {
        let given = |key: &str| (msg.data.get(key)).map_or("undefined".into(), js::string);
        let error = format!(
            "Received invalid image block request (offset={}, maximumDataSize={})",
            given("fileOffset"),
            given("maximumDataSize")
        );
        actions.extend(fail(meta.device, meta.store, &error));
        actions.push(answer(msg, COMMAND, json!({"status": status::ABORT})));
        return actions;
    };
    let params = json!({
        "status": status::SUCCESS,
        "fileOffset": offset,
        "dataSize": data.len(),
        "data": data,
    });
    actions.push(answer(msg, COMMAND, of_image(params)));
    actions
}

/// `completeW600WeeklyScheduleUpload`
fn complete() -> Action {
    Action::for_device(|device, store, _| {
        with(device, store, |u| {
            let operation = u.stage.take().map(|s| s.operation).unwrap_or_default();
            u.operation = operation;
            tracing::info!(
                "W600 {} completed for {}",
                operation.describe(),
                device.ieee_addr
            );
            u.set(Status::Success, "");
        });
        vec![
            cancel_timer(),
            Action::PublishState(payload(Status::Success)),
        ]
    })
}

/// `commandUpgradeEndRequest`
fn on_end(msg: &ZclMessage, meta: &Meta, _: &Stage) -> Vec<Action> {
    if !matches(msg, true) {
        return vec![];
    }
    if let Some(failed) = msg.data.get("status").filter(|s| js::number(s) != 0.0) {
        let error = format!(
            "Device ended the OTA transfer with status {}",
            js::string(failed)
        );
        return fail(meta.device, meta.store, &error);
    }
    let params = of_image(json!({"currentTime": 0, "upgradeTime": 0}));
    vec![answer(msg, "upgradeEndResponse", params), complete()]
}

/// The answers to the device's OTA requests while an image is staged; without one they are
/// left to zigbee2mqtt's OTA updates.
pub(super) fn responders() -> Vec<Responder> {
    type Respond = fn(&ZclMessage, &Meta, &Stage) -> Vec<Action>;
    let on = |command: &str, respond: Respond| Responder {
        cluster: "genOta".into(),
        types: vec![MessageType::Command(command.into())],
        respond: RespondImpl::Native(Arc::new(move |msg, meta| {
            let ieee = meta.device.ieee_addr;
            match with(meta.device, meta.store, |u| u.active(ieee)) {
                Some(stage) => respond(msg, meta, &stage),
                None => vec![],
            }
        })),
    };
    vec![
        on("queryNextImageRequest", on_query),
        on("imageBlockRequest", on_block),
        on("upgradeEndRequest", on_end),
    ]
}
