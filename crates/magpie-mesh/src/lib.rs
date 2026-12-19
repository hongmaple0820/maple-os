pub mod discovery;
pub mod e2ee;
pub mod identity;
pub mod node;
pub mod outbox;
pub mod protocol;
pub mod relay_host;
pub mod tls;

pub use discovery::{discover_mesh_routes, DiscoveryReport};
pub use e2ee::{
    build_aad, build_nonce, compute_mailbox_id, derive_direction_keys, E2eeHandshakeAccept,
    E2eeHandshakeInit, E2eePendingClient, E2eeRole, E2eeSession, RelayEnvelope, RelayWireFrame,
    E2EE_PROTOCOL_VERSION,
};
pub use identity::MeshIdentity;
pub use node::{
    mesh_plugin, DecideRpcOutcome, DeviceTaskRpcOutcome, MeshDelegate, MeshNode, PairingBundle,
    PromptRpcOutcome, PtySpawnRpcOutcome, RemotePeerStatus,
};
pub use outbox::{OutboxEntry, OutboxKind, SyncOutbox};
pub use protocol::{
    encode_pairing_uri, parse_pairing_uri, render_pairing_qr_svg, sign_decide_payload,
    sign_device_task_payload, sign_prompt_payload, validate_pairing_against_local,
    MeshWireMessage, NodeSnapshotPayload,
};
pub use relay_host::{validate_relay_host_url, RelayHostConfig, RelayHostStatus};
