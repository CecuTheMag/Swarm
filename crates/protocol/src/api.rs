//! Request and response bodies of the console's REST API (spec 0010): accounts,
//! invitations, networks, their devices, members and API keys.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::Backend;

/// The signed-in account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct Me {
    pub id: Uuid,
    pub email: String,
    pub name: String,
    pub is_admin: bool,
    /// Signs in with a code from an authenticator app too (spec 0052).
    #[serde(default)]
    pub second_step: bool,
    /// An administrator who has to switch it on before administering.
    #[serde(default)]
    pub second_step_first: bool,
}

/// Where an account is open (spec 0052).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct SessionView {
    pub id: Uuid,
    /// "Firefox · Windows"; empty when the browser did not say.
    pub device: String,
    #[ts(type = "number")]
    pub since: i64,
    #[ts(type = "number")]
    pub last_used: i64,
    /// The one that asks.
    pub this: bool,
}

/// Everything the server keeps about a person (spec 0055). Times are Unix milliseconds.
/// Other people are never named in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct MyData {
    #[ts(type = "number")]
    pub written_at: i64,
    pub email: String,
    pub name: String,
    pub platform_admin: bool,
    #[ts(type = "number")]
    pub created_at: i64,
    #[ts(type = "number | null")]
    pub last_login_at: Option<i64>,
    #[ts(type = "number | null")]
    pub second_step_since: Option<i64>,
    pub networks: Vec<MyNetwork>,
    pub sessions: Vec<SessionView>,
    pub invitations: Vec<MyInvitation>,
    pub requests: Vec<MyRequest>,
    pub journal: Vec<MyJournalLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct MyNetwork {
    pub network: String,
    pub role: Role,
    #[ts(type = "number")]
    pub since: i64,
}

/// An invitation sent to the person's address, or that they used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct MyInvitation {
    pub network: Option<String>,
    #[ts(type = "number")]
    pub sent_at: i64,
    #[ts(type = "number | null")]
    pub used_at: Option<i64>,
}

/// What the person wrote when asking for an account or a new password.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct MyRequest {
    pub name: String,
    pub note: String,
    #[ts(type = "number")]
    pub sent_at: i64,
}

/// A line of a journal (spec 0053) that is about the person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct MyJournalLine {
    #[ts(type = "number")]
    pub at: i64,
    /// None for the platform's own journal.
    pub network: Option<String>,
    pub action: JournalAction,
    pub by_me: bool,
    pub to_me: bool,
    pub thing: Option<String>,
    pub detail: Option<String>,
}

/// The second step at sign-in (spec 0052).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct SecondStep {
    pub on: bool,
    /// Recovery codes not used yet.
    pub recovery_left: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct SecondStepKey {
    /// Base32, for the authenticator app.
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct Password {
    pub password: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct Code {
    pub code: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct PasswordAndCode {
    pub password: String,
    /// From the authenticator app, or a recovery code.
    pub code: String,
}

/// Shown once; the coordinator keeps only their hashes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct RecoveryCodes {
    pub codes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct Login {
    pub email: String,
    pub password: String,
    /// For an account with the second step on: from the app, or a recovery code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub code: Option<String>,
}

/// What an invitation link offers, before it is accepted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct InviteInfo {
    pub email: Option<String>,
    pub network_name: Option<String>,
    pub role: Option<Role>,
    /// Whoever sent it.
    pub invited_by: Option<String>,
}

/// Accepting an invitation creates an account; a signed-in account that accepts one
/// only joins the network (both fields are then ignored).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct AcceptInvite {
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub password: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct CreateInvite {
    #[serde(default)]
    pub email: Option<String>,
    /// For a network invitation; the platform admin's account invitations have none.
    #[serde(default)]
    pub role: Option<Role>,
}

/// The link is shown once; only its hash is stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct CreatedInvite {
    pub token: String,
    #[ts(type = "number")]
    pub expires_at: i64,
}

/// What someone without a way in asks for on the sign-in page (spec 0044).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AccessKind {
    Access,
    Password,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct AskAccess {
    pub kind: AccessKind,
    pub email: String,
    #[serde(default)]
    pub name: String,
    /// Who they are, in their own words: the school, the subject.
    #[serde(default)]
    pub note: String,
}

/// A request as the platform admin sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct AccessRequestView {
    pub id: Uuid,
    pub kind: AccessKind,
    pub email: String,
    pub name: String,
    pub note: String,
    /// There is an account with this email: the answer is a link for a new password.
    pub has_account: bool,
    #[ts(type = "number")]
    pub created_at: i64,
    /// When a link was last made for it.
    #[ts(type = "number | null")]
    pub answered_at: Option<i64>,
}

/// A link the platform admin sends to one person. Shown once; only its hash is stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct OneTimeLink {
    /// `access`: an invitation (`/invite/{token}`); `password`: `/password/{token}`.
    pub kind: AccessKind,
    pub token: String,
    pub email: String,
    #[ts(type = "number")]
    pub expires_at: i64,
}

/// Whose password a link sets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct PasswordLinkInfo {
    pub email: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct SetPassword {
    pub password: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct ChangePassword {
    pub current: String,
    pub password: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct UpdateMe {
    pub name: String,
}

/// Deleting an account is confirmed with its password.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct DeleteMe {
    pub password: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Role {
    Viewer,
    Admin,
    Owner,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Viewer => "viewer",
            Self::Admin => "admin",
            Self::Owner => "owner",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "viewer" => Self::Viewer,
            "admin" => Self::Admin,
            "owner" => Self::Owner,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum JoinMode {
    /// Anyone with the join link adds a device.
    Open,
    /// A device waits until an admin approves it.
    Approval,
}

/// When a network's devices may compute: windows in the network's time zone. A window
/// whose `to` is not after `from` runs past midnight (15:00–08:00).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct Hours {
    /// IANA name, e.g. "Europe/Sofia".
    pub timezone: String,
    pub windows: Vec<HoursWindow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct HoursWindow {
    /// ISO weekdays the window starts on: 1 = Monday … 7 = Sunday.
    pub days: Vec<u8>,
    /// "HH:MM".
    pub from: String,
    pub to: String,
}

/// A network as its members see it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct NetworkView {
    pub id: Uuid,
    pub name: String,
    pub join_code: String,
    pub role: Role,
    pub join_mode: JoinMode,
    pub max_power: u32,
    pub hours: Option<Hours>,
    pub paused: bool,
    pub lend_idle: bool,
    /// Days after which most parts of a finished job are deleted, its result kept (spec
    /// 0039); null: never.
    #[serde(default)]
    pub keep_units_days: Option<u32>,
    /// The public volunteer network.
    pub public: bool,
    pub devices_online: u32,
    pub devices_total: u32,
    #[ts(type = "number")]
    pub created_at: i64,
}

/// Whether a kind of job can run in a network now (spec 0043).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct Ready {
    /// Computers connected now, without paused ones.
    pub connected: u32,
    /// Those of them that could compute it.
    pub able: u32,
    /// How many must agree on each part.
    pub needed: u32,
    /// How long one part took lately in this network; null: none was computed yet.
    pub part_ms: Option<u32>,
    /// What stands in the way; null: it would start at once.
    pub obstacle: Option<Obstacle>,
    /// When the network's hours next begin, if they are what stands in the way.
    #[ts(type = "number | null")]
    pub opens_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Obstacle {
    Paused,
    /// Outside the network's hours.
    Closed,
    NoneConnected,
    /// Computers are connected, but none that could compute it.
    NoneAble,
    /// Fewer than must agree on each part.
    TooFew,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct CreateNetwork {
    pub name: String,
}

/// Fields left out stay as they are; `hours: null` means always.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct UpdateNetwork {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub join_mode: Option<JoinMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub max_power: Option<u32>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "serde_with_double_option"
    )]
    #[ts(optional = nullable, as = "Option<Hours>")]
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Hours>))]
    pub hours: Option<Option<Hours>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub paused: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub lend_idle: Option<bool>,
    /// Owners only, since it deletes; null keeps everything for good.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "serde_with_double_option"
    )]
    #[ts(optional = nullable, as = "Option<u32>")]
    #[cfg_attr(feature = "openapi", schema(value_type = Option<u32>))]
    pub keep_units_days: Option<Option<u32>>,
    /// True issues a new join code; links and QR codes with the old one stop working.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub new_join_code: Option<bool>,
}

/// The room a network's jobs take on the server (spec 0039).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct StorageView {
    pub jobs: u32,
    /// Parts kept of them.
    pub units: u32,
    #[ts(type = "number")]
    pub bytes: i64,
    /// What the asked setting would delete, and from how many jobs.
    pub free_jobs: u32,
    pub free_units: u32,
    #[ts(type = "number")]
    pub free_bytes: i64,
}

/// `PATCH /api/networks/{id}/jobs/{job}` (spec 0038).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct UpdateJob {
    /// Puts a finished job away, or back in the list.
    pub hidden: bool,
}

/// Tells a missing field (leave as is) from `null` (clear).
mod serde_with_double_option {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<T: Serialize, S: Serializer>(
        value: &Option<Option<T>>,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(inner) => inner.serialize(s),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        d: D,
    ) -> Result<Option<Option<T>>, D::Error> {
        Option::<T>::deserialize(d).map(Some)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum DeviceStatus {
    Active,
    Pending,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct DeviceView {
    pub id: Uuid,
    pub name: Option<String>,
    /// The number of a computer with the app in its network (spec 0071).
    pub number: Option<u32>,
    pub status: DeviceStatus,
    pub paused: bool,
    pub backend: Backend,
    pub vendor: String,
    pub architecture: String,
    pub units_done: u32,
    /// Connected right now.
    pub online: bool,
    #[ts(type = "number")]
    pub first_seen_at: i64,
    #[ts(type = "number")]
    pub last_seen_at: i64,
    /// The program it last connected with, e.g. `swarm-agent-0.1.2`; none if it has not
    /// connected since this is kept.
    pub client_version: Option<String>,
    /// Not connected because somebody uses the computer; it said so within the last
    /// minutes (spec 0051).
    pub resting: bool,
    /// Turned away for wrong results (spec 0004); what it computed is computed again.
    pub blocked: bool,
}

/// `GET /api/lab-installer` (spec 0051).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct LabInstaller {
    pub version: String,
    /// In bytes.
    #[ts(type = "number")]
    pub size: u64,
    /// Lower-case hex.
    pub sha256: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct UpdateDevice {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub paused: Option<bool>,
    /// Admits a device waiting for approval.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub approve: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct MemberView {
    pub account_id: Uuid,
    pub name: String,
    /// Only the network's administrators see the others' (spec 0055).
    pub email: Option<String>,
    pub role: Role,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct UpdateMember {
    pub role: Role,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct ApiKeyView {
    pub id: Uuid,
    pub label: String,
    #[ts(type = "number")]
    pub created_at: i64,
    #[ts(type = "number | null")]
    pub last_used_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct CreateApiKey {
    pub label: String,
}

/// The key is shown once; only its hash is stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct CreatedApiKey {
    pub id: Uuid,
    pub key: String,
}

/// An account, for the platform admin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct AccountView {
    pub id: Uuid,
    pub email: String,
    pub name: String,
    pub is_admin: bool,
    #[serde(default)]
    pub second_step: bool,
    #[ts(type = "number")]
    pub created_at: i64,
    #[ts(type = "number | null")]
    pub last_login_at: Option<i64>,
}

/// A feature the platform admin switches on and off (spec 0020).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct FeatureFlag {
    pub key: String,
    pub enabled: bool,
    /// What it switches, in the console's language.
    pub description: String,
    #[ts(type = "number")]
    pub updated_at: i64,
    /// The account that switched it last, if it still exists.
    pub updated_by: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct UpdateFeatureFlag {
    pub enabled: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_journals_actions_are_read_as_they_are_written() {
        // The first and the last, and one of two words.
        for did in [
            JournalAction::NetworkMade,
            JournalAction::SecondStepRemoved,
            JournalAction::FeatureSwitched,
        ] {
            assert_eq!(JournalAction::parse(did.as_str()), Some(did));
            assert_eq!(serde_json::to_value(did).unwrap(), json!(did.as_str()));
        }
        assert_eq!(JournalAction::parse("made up"), None);
    }

    #[test]
    fn update_network_tells_missing_from_null() {
        let keep: UpdateNetwork = serde_json::from_value(json!({})).unwrap();
        assert_eq!(keep.hours, None);
        let clear: UpdateNetwork = serde_json::from_value(json!({ "hours": null })).unwrap();
        assert_eq!(clear.hours, Some(None));
        let set: UpdateNetwork = serde_json::from_value(json!({
            "hours": { "timezone": "Europe/Sofia", "windows": [] }
        }))
        .unwrap();
        assert!(matches!(set.hours, Some(Some(_))));
    }

    #[test]
    fn roles_are_ordered_by_power() {
        assert!(Role::Viewer < Role::Admin && Role::Admin < Role::Owner);
        for r in [Role::Viewer, Role::Admin, Role::Owner] {
            assert_eq!(Role::parse(r.as_str()), Some(r));
        }
    }
}

/// What one device did during a network's opening hours (spec 0022, idle telemetry).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct TelemetryTotals {
    /// Minutes the computer was on with the agent running.
    pub on: u32,
    pub idle: u32,
    pub in_use: u32,
    pub computing: u32,
    pub on_battery: u32,
    /// Idle minutes over minutes on; None with no minutes on.
    pub idle_share: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct DeviceTelemetry {
    pub device_id: Uuid,
    pub name: Option<String>,
    /// The number of a computer with the app in its network (spec 0071).
    pub number: Option<u32>,
    pub totals: TelemetryTotals,
}

/// A network's idle telemetry over days and opening hours (spec 0022).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct TelemetryReport {
    /// First and last day, inclusive (YYYY-MM-DD, in `timezone`).
    pub from: String,
    pub to: String,
    /// Opening hours: hours starting at `open_from` up to before `open_to`, local time.
    pub open_from: u8,
    pub open_to: u8,
    /// Monday to Friday only.
    pub weekdays: bool,
    pub timezone: String,
    pub devices: Vec<DeviceTelemetry>,
    pub total: TelemetryTotals,
}

/// One incident of a network's device (spec 0034).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct DeviceIncident {
    pub device_id: Uuid,
    pub device_name: String,
    #[serde(flatten)]
    #[ts(flatten)]
    pub incident: crate::heal::Incident,
}

/// The same kind of fault on several devices within an hour (spec 0034).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct HealthPattern {
    pub check: crate::heal::Check,
    /// The symptom of the latest incident of the pattern.
    pub symptom: String,
    pub devices: Vec<String>,
    /// Of those devices, how many healed.
    pub healed: u32,
    /// The pattern's first and latest incident, Unix milliseconds.
    #[ts(type = "number")]
    pub first_at: i64,
    #[ts(type = "number")]
    pub last_at: i64,
}

/// A network's health over the last day (spec 0034).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct HealthReport {
    /// Newest first.
    pub incidents: Vec<DeviceIncident>,
    pub patterns: Vec<HealthPattern>,
    pub healed: u32,
    /// Healed by a fixed rule, the device's own model, another device's model.
    pub by_rule: u32,
    pub by_local: u32,
    pub by_peer: u32,
}

/// A model's summary of a network's health (spec 0034).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct HealthSummary {
    /// In Bulgarian.
    pub text: String,
    /// The model that wrote it.
    pub model: String,
}

/// One agent made of many computers (spec 0035): a goal, split by a model into parts that
/// the network's computers write at the same time and check, then merged and tested.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct CreateTeam {
    /// A model of `templates/code/catalog.json`.
    pub model: String,
    /// What the module must do, in words.
    pub goal: String,
    /// Tests the finished module must pass (`test_*` functions); without them, every
    /// part's tests and checks together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tests: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum TeamStatus {
    Planning,
    Writing,
    Testing,
    Repairing,
    Done,
    Failed,
}

/// A part of the plan: functions one computer writes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct TeamPart {
    pub name: String,
    pub functions: Vec<String>,
    pub description: String,
    /// Other parts whose functions this one calls.
    #[serde(default)]
    pub uses: Vec<String>,
    /// Tests the part's writer runs while it works.
    pub tests: String,
    /// Tests only the checkers see.
    pub checks: String,
}

/// A job a run started, and what for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct TeamStep {
    /// `plan`, `write`, `check`, `test` or `repair`.
    pub phase: String,
    /// The wave of a `write` or `check` step, from 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub wave: Option<u32>,
    pub job_id: Uuid,
}

/// How one part turned out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct TeamPartResult {
    pub name: String,
    pub wave: u32,
    /// The computer that wrote the accepted version.
    pub written_by: String,
    /// The computers whose checks of it agreed.
    pub checked_by: Vec<String>,
    pub passed: u32,
    pub total: u32,
    /// Written a second time after failing its checks.
    pub rewritten: bool,
}

/// A failing test of the whole module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct TeamFailure {
    pub name: String,
    pub outcome: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct TeamResult {
    /// The merged module, `solution.py`.
    pub module: String,
    /// Every test of the whole passed.
    pub solved: bool,
    pub passed: u32,
    pub total: u32,
    pub failures: Vec<TeamFailure>,
    /// The kept module is the repaired one.
    pub repaired: bool,
    pub parts: Vec<TeamPartResult>,
    /// Computers that wrote or checked anything of the run.
    pub computers: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct TeamRun {
    pub id: Uuid,
    pub network_id: Uuid,
    pub model: String,
    pub goal: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tests: Option<String>,
    pub status: TeamStatus,
    /// The plan, once there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub plan: Option<Vec<TeamPart>>,
    pub steps: Vec<TeamStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub result: Option<TeamResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
    #[ts(type = "number")]
    pub created_at: i64,
    #[ts(type = "number | null")]
    pub finished_at: Option<i64>,
}

/// What a job, or a team run's jobs together, took (spec 0066).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct Effort {
    /// False once the job's parts were thinned out (spec 0060): the rest counts only what is
    /// left.
    pub complete: bool,
    pub parts: u32,
    /// Answers the computers sent; more than the parts when these are checked by others.
    pub answers: u32,
    /// The computers' working time together, in milliseconds.
    #[ts(type = "number")]
    pub work_ms: i64,
    /// When the first part was given to a computer.
    #[ts(type = "number | null")]
    pub started_at: Option<i64>,
    /// When the latest answer came.
    #[ts(type = "number | null")]
    pub last_at: Option<i64>,
    /// When the job or the run ended, whatever its result; empty while it goes on.
    #[ts(type = "number | null")]
    pub finished_at: Option<i64>,
    pub computers: u32,
    /// Who did what, most work first; empty for volunteers' computers.
    pub by_computer: Vec<EffortOf>,
}

/// One computer's share of an [`Effort`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct EffortOf {
    pub name: String,
    pub answers: u32,
    #[ts(type = "number")]
    pub work_ms: i64,
}

/// What an administrator did (spec 0053).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub enum JournalAction {
    NetworkMade,
    NetworkDeleted,
    RulesChanged,
    Invited,
    MemberJoined,
    RoleChanged,
    MemberRemoved,
    MemberLeft,
    KeyMade,
    KeyRevoked,
    DeviceApproved,
    DeviceRemoved,
    JobStopped,
    JobAccepted,
    JobDeleted,
    SchoolMade,
    SchoolChanged,
    SchoolDeleted,
    ProgramAdded,
    ProgramOffered,
    ProgramDecided,
    PasswordLinkMade,
    SecondStepRemoved,
    RequestDismissed,
    FeatureSwitched,
}

impl JournalAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NetworkMade => "network_made",
            Self::NetworkDeleted => "network_deleted",
            Self::RulesChanged => "rules_changed",
            Self::Invited => "invited",
            Self::MemberJoined => "member_joined",
            Self::RoleChanged => "role_changed",
            Self::MemberRemoved => "member_removed",
            Self::MemberLeft => "member_left",
            Self::KeyMade => "key_made",
            Self::KeyRevoked => "key_revoked",
            Self::DeviceApproved => "device_approved",
            Self::DeviceRemoved => "device_removed",
            Self::JobStopped => "job_stopped",
            Self::JobAccepted => "job_accepted",
            Self::JobDeleted => "job_deleted",
            Self::SchoolMade => "school_made",
            Self::SchoolChanged => "school_changed",
            Self::SchoolDeleted => "school_deleted",
            Self::ProgramAdded => "program_added",
            Self::ProgramOffered => "program_offered",
            Self::ProgramDecided => "program_decided",
            Self::PasswordLinkMade => "password_link_made",
            Self::SecondStepRemoved => "second_step_removed",
            Self::RequestDismissed => "request_dismissed",
            Self::FeatureSwitched => "feature_switched",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        serde_json::from_value(serde_json::Value::from(text)).ok()
    }

    /// Done many times in a row while working on one thing.
    pub fn repeats(self) -> bool {
        matches!(self, Self::RulesChanged | Self::SchoolChanged)
    }
}

/// One line of a journal (spec 0053).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[ts(export)]
pub struct JournalEntry {
    #[ts(type = "number")]
    pub id: i64,
    #[ts(type = "number")]
    pub at: i64,
    /// Whoever did it; neither a person nor a key once the account is deleted.
    pub who: Option<String>,
    /// The API key that did it, by its name.
    pub key: Option<String>,
    pub action: JournalAction,
    /// The person it was done to.
    pub person: Option<String>,
    /// The thing it was done to: a school, a key, a computer.
    pub thing: Option<String>,
    /// What about it: the rules changed (comma-separated), a role, a kind of job.
    pub detail: Option<String>,
}
