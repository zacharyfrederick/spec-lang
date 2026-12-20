// First-principles specification for a local-first, collaborative word processor
// compiled to Rust + WebAssembly (Canvas / WebGPU + EditContext + CRDT/Eg-walker).
//
// Proves cross-machine safety invariants (modal exclusivity, IME vs pointer isolation,
// read-only write guards, font-before-layout ordering, and offline-capable CRDT sync)
// while boxing text shaping, pagination, canvas painting, EditContext/a11y syncing,
// and OPFS/WebSocket I/O behind typed PureHoles, EffectHoles, and AsyncHoles.

use std::net::Connection;
use std::ui::{EpochFetch, InputFocus, PointerCapture, SavedDraft};

type CharOffset = u64;
type DocRev = u64;

// Instant document/UI choices stay plain `type` unions & structs, not state machines.
type PageSize = Letter | A4 | Legal;
type Alignment = Left | Center | Right | Justify;
type ModalKind = FindReplace | FontPicker | ExportDialog | CommentThread;
type DragTarget = TextSelect | ImageResize | ColumnDivider | TableBorder;
type ExportFormat = Pdf | Docx | Html | Markdown;

type PageSetup {
    size: PageSize,
    margin_pt: u16,
    zoom_pct: u16,
}

type Selection {
    anchor: CharOffset,
    head: CharOffset,
}

type LayoutMetrics {
    doc_rev: DocRev,
    page_count: u32,
    line_count: u32,
}

type FontAtlas {
    family: String,
    glyph_count: u32,
}

type PeerDelta {
    peer_id: String,
    rev: DocRev,
    op_count: u32,
}

type ExportArtifact {
    format: ExportFormat,
    byte_len: u64,
}

// Document permission mode: ReadOnly viewers can scroll/select/copy,
// while Editing and Suggesting may mutate the CRDT oplog and start IME composition.
enum EditAccess {
    ReadOnly
        -> Editing on GrantEdit
        -> Suggesting on GrantSuggest,

    Editing
        -> ReadOnly on RevokeEdit
        -> Suggesting on SwitchToSuggest,

    Suggesting
        -> Editing on SwitchToEdit
        -> ReadOnly on RevokeEdit,
}

// Browser IME / EditContext preedit lifecycle.
// While Composing, partial characters live in a transient preedit span and must not
// collide with pointer drags, modal focus steals, or premature undo checkpoints.
enum ImeComposition {
    Idle
        -> Composing on BeginCompose,

    Composing { start_offset: CharOffset, preedit_len: u64 }
        -> Composing on UpdateCompose
        -> Idle on CommitCompose
        -> Idle on CancelCompose,

    * -> Idle on ForceCancel,
}

// Incremental text shaping + pagination pipeline (Parley / cosmic-text in WASM/Worker).
enum LayoutPipeline {
    UnlaidOut
        -> Relayouting on BeginLayout,

    Relayouting { doc_rev: DocRev, epoch: u64 }
        -> Clean on LayoutDone
        -> Dirty on Invalidate,

    Clean { doc_rev: DocRev, page_count: u32 }
        -> Dirty on Invalidate,

    Dirty { doc_rev: DocRev, dirty_block: u32 }
        -> Dirty on Invalidate
        -> Relayouting on BeginLayout,
}

invariant LayoutPipeline {
    Clean {
        page_count > 0;
    }

    Relayouting {
        epoch > 0;
    }

    Relayouting -> Clean on LayoutDone {
        next.doc_rev == prev.doc_rev;
    }
}

// Real-time CRDT / Eg-walker peer synchronization channel.
enum SyncChannel {
    Offline
        -> Handshaking on StartSync,

    Handshaking { epoch: u64 }
        -> Synced on SyncReady
        -> Offline on Disconnect,

    Synced { epoch: u64, acked_rev: DocRev }
        -> Synced on ApplyDelta
        -> Flushing on PushLocal
        -> Offline on Disconnect,

    Flushing { epoch: u64, pending_rev: DocRev }
        -> Synced on AckPush
        -> Offline on Disconnect,

    * -> Offline on ForceOffline,
}

invariant SyncChannel {
    Handshaking {
        epoch > 0;
    }

    Synced {
        epoch > 0;
    }

    Flushing {
        epoch > 0;
    }

    Synced -> Synced on ApplyDelta {
        next.epoch == prev.epoch;
        next.acked_rev >= prev.acked_rev;
    }

    Flushing -> Synced on AckPush {
        next.epoch == prev.epoch;
        next.acked_rev >= prev.pending_rev;
    }
}

// Interactive editing surface: coordinates focus, pointer drags, IME preedit,
// edit permissions, font loading, and incremental pagination.
system WordProcessorSurface {
    page_setup: PageSetup,
    access: EditAccess = ReadOnly,
    focus: InputFocus<ModalKind> = Canvas,
    pointer: PointerCapture<DragTarget> = Idle,
    ime: ImeComposition = Idle,
    fonts: EpochFetch<FontAtlas> = Empty,
    layout: LayoutPipeline = UnlaidOut,

    // --- Access control ---

    atomic GrantEditing {
        access: ReadOnly -> Editing on GrantEdit;
    }

    atomic GrantSuggesting {
        access: ReadOnly -> Suggesting on GrantSuggest;
    }

    atomic SwitchToSuggesting {
        access: Editing -> Suggesting on SwitchToSuggest;
    }

    atomic SwitchToEditing {
        access: Suggesting -> Editing on SwitchToEdit;
    }

    atomic RevokeEditing {
        access: Editing -> ReadOnly on RevokeEdit;
        ime:    *       -> Idle     on ForceCancel;
    }

    atomic RevokeSuggesting {
        access: Suggesting -> ReadOnly on RevokeEdit;
        ime:    *          -> Idle     on ForceCancel;
    }

    // --- Focus & modal exclusivity ---

    atomic FocusToolbarInput {
        focus: Canvas -> TextInput on FocusInput;
        ime:   *      -> Idle      on ForceCancel;
    }

    atomic BlurToolbarInput {
        focus: TextInput -> Canvas on BlurInput;
    }

    atomic OpenDialog {
        require !(focus is Modal);
        focus:   * -> Modal on OpenModal;
        pointer: * -> Idle  on ForceRelease;
        ime:     * -> Idle  on ForceCancel;
    }

    atomic SwitchDialog {
        focus: Modal -> Modal on SwitchModal;
    }

    atomic CloseDialog {
        focus: Modal -> Canvas on CloseModal;
    }

    // --- Pointer capture (selection drag, image resize, table borders) ---

    atomic BeginDrag {
        require focus == Canvas;
        require !(ime is Composing);
        pointer: Idle -> Capturing on Grab;
    }

    atomic MoveDrag {
        pointer: Capturing -> Capturing on Move;
    }

    atomic EndDrag {
        pointer: Capturing -> Idle on Release;
    }

    atomic CancelDrag {
        pointer: Capturing -> Idle on Cancel;
    }

    // --- IME / EditContext composition ---

    atomic StartIme {
        require focus == Canvas;
        require access != ReadOnly;
        require pointer == Idle;
        ime: Idle -> Composing on BeginCompose;
    }

    atomic UpdateIme {
        ime: Composing -> Composing on UpdateCompose;
    }

    atomic CommitIme {
        require !(layout == UnlaidOut);
        ime:    Composing -> Idle  on CommitCompose;
        layout: *         -> Dirty on Invalidate;
    }

    atomic CommitImeBeforeFirstLayout {
        require layout == UnlaidOut;
        ime: Composing -> Idle on CommitCompose;
    }

    atomic CancelIme {
        ime: Composing -> Idle on CancelCompose;
    }

    // --- Font atlas loading & incremental pagination ---

    atomic LoadFonts {
        require fonts == Empty || fonts is Failed;
        fonts: * -> Loading on Fetch;
    }

    atomic FontsLoaded {
        fonts: Loading -> Ready on Resolve;
    }

    atomic FontsLoadFailed {
        fonts: Loading -> Failed on Reject;
    }

    atomic RefreshFonts {
        fonts: Ready -> Refreshing on Refresh;
    }

    atomic FontsRefreshed {
        fonts: Refreshing -> Ready on Resolve;
    }

    atomic FontsRefreshFailed {
        fonts: Refreshing -> Ready on RefreshFailed;
    }

    atomic ApplyEditToLayout {
        require access != ReadOnly;
        require !(layout == UnlaidOut);
        layout: * -> Dirty on Invalidate;
    }

    atomic StartFirstLayout {
        require fonts is Ready || fonts is Refreshing;
        layout: UnlaidOut -> Relayouting on BeginLayout;
    }

    atomic StartIncrementalLayout {
        require fonts is Ready || fonts is Refreshing;
        layout: Dirty -> Relayouting on BeginLayout;
    }

    atomic FinishLayout {
        layout: Relayouting -> Clean on LayoutDone;
    }
}

invariant WordProcessorSurface {
    page_setup.zoom_pct >= 25;
    page_setup.zoom_pct <= 400;
    page_setup.margin_pt >= 18;

    // A modal owns keyboard and pointer attention: never dragging or composing underneath.
    !(focus is Modal && pointer is Capturing);
    !(focus is Modal && ime is Composing);

    // Read-only documents never accept IME preedit composition.
    !(access == ReadOnly && ime is Composing);

    // Pointer drags and IME composition are mutually exclusive to protect cursor offsets.
    !(ime is Composing && pointer is Capturing);

    // Never shape/paginate or claim a clean layout before the initial font atlas is ready.
    !(fonts == Empty && (layout is Clean || layout is Relayouting));
    !(fonts is Loading && (layout is Clean || layout is Relayouting));
    !(fonts is Failed && (layout is Clean || layout is Relayouting));
}

// Local-first persistence (OPFS/IndexedDB) + optional live CRDT sync over WebSocket.
// Local edits and saves continue working even while the sync socket is Offline or Closed.
system CollabDocument {
    conn: Connection = Disconnected,
    sync: SyncChannel = Offline,
    draft: SavedDraft<DocRev>,

    // --- Network & CRDT sync lifecycle ---

    atomic ConnectSocket {
        conn: Disconnected -> Connecting on Connect;
    }

    atomic SocketConnected {
        conn: Connecting -> Connected   on ConnectedOk;
        sync: Offline    -> Handshaking on StartSync;
    }

    atomic SocketConnectFailedRetry {
        conn: Connecting -> Reconnecting on ConnectFailed;
    }

    atomic SocketConnectFailedClose {
        conn: Connecting -> Closed  on ConnectFailed;
        sync: *          -> Offline on ForceOffline;
    }

    atomic SocketRetry {
        conn: Reconnecting -> Connecting on Retry;
    }

    atomic SocketRetryExhausted {
        conn: Reconnecting -> Closed  on Retry;
        sync: *            -> Offline on ForceOffline;
    }

    atomic SocketDropped {
        conn: Connected -> Reconnecting on Dropped;
        sync: *         -> Offline      on ForceOffline;
    }

    atomic CloseSocket {
        require !(conn == Closed);
        conn: * -> Closed  on Close;
        sync: * -> Offline on ForceOffline;
    }

    atomic HandshakeComplete {
        require conn is Connected;
        sync: Handshaking -> Synced on SyncReady;
    }

    atomic ReceivePeerDelta {
        require conn is Connected;
        sync: Synced -> Synced on ApplyDelta;
    }

    atomic PushLocalOps {
        require conn is Connected;
        sync: Synced -> Flushing on PushLocal;
    }

    atomic PeerAckedPush {
        require conn is Connected;
        sync: Flushing -> Synced on AckPush;
    }

    // --- Local-first OPFS / IndexedDB persistence (independent of network state) ---

    atomic MarkDraftDirty {
        draft: Clean -> Dirty on EditDraft;
    }

    atomic EditDirtyDraft {
        draft: Dirty -> Dirty on EditDraft;
    }

    atomic BeginLocalSave {
        draft: Dirty -> Saving on Save;
    }

    atomic LocalSaveSucceeded {
        draft: Saving -> Clean on SaveOk;
    }

    atomic LocalSaveFailed {
        draft: Saving -> SaveFailed on SaveErr;
    }

    atomic RetryLocalSave {
        draft: SaveFailed -> Saving on RetrySave;
    }

    atomic EditAfterSaveFailure {
        draft: SaveFailed -> Dirty on EditDraft;
    }

    atomic DiscardLocalDraft {
        draft: Dirty -> Clean on Discard;
    }
}

invariant CollabDocument {
    // CRDT sync channel can never be handshaking, live, or flushing without a live socket.
    !(!(conn is Connected) && sync is Handshaking);
    !(!(conn is Connected) && sync is Synced);
    !(!(conn is Connected) && sync is Flushing);
}

// --- Pure WASM Core (compiled into `PureHoles`) ---
// Deterministic, zero DOM/JS dependency; natively testable with `cargo test`.
fn apply_crdt_edit(doc_rev: DocRev, sel: Selection, text: String) -> Result<DocRev, String> implement;
fn merge_peer_delta(local_rev: DocRev, delta: PeerDelta) -> Result<DocRev, String> implement;
fn shape_and_paginate(doc_rev: DocRev, setup: PageSetup, atlas: FontAtlas) -> Result<LayoutMetrics, String> implement;
fn hit_test_point(doc_rev: DocRev, x_px: f32, y_px: f32) -> Result<CharOffset, String> implement;

// --- Synchronous Browser / Canvas / EditContext Bridge (compiled into `EffectHoles`) ---
// Thin `wasm-bindgen` bindings to Canvas2D/WebGPU, EditContext, and the hidden a11y tree.
effect paint_canvas_viewport(metrics: LayoutMetrics, sel: Selection) -> Result<(), String> implement;
effect sync_edit_context_bounds(sel: Selection, ime_active: bool) -> Result<(), String> implement;
effect update_a11y_tree(doc_rev: DocRev, sel: Selection) -> Result<(), String> implement;

// --- Async I/O & Worker Boundary (compiled into `AsyncHoles`) ---
// Non-blocking fetches, OPFS persistence, WebSocket sync, and Worker-side PDF/DOCX export.
async effect fetch_font_atlas(epoch: u64, family: String) -> Result<FontAtlas, String> implement;
async effect save_oplog_opfs(doc_rev: DocRev) -> Result<DocRev, String> implement;
async effect push_crdt_delta(session_id: String, rev: DocRev) -> Result<DocRev, String> implement;
async effect export_document(doc_rev: DocRev, format: ExportFormat) -> Result<ExportArtifact, String> implement;
