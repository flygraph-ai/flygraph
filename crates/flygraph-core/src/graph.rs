use crate::clock::{Clock, SystemClock};
use crate::error::{CoreError, map_store, reject_detail};
use crate::observe::{
    EdgeView, EntityType, KeyLookup, NodeView, Observation, active_claims, active_edges,
    active_nodes, as_of, claim_of, claims_filtered, edge_view, edges_filtered, entity_type,
    event_of, key_lookup, kinds_of, list_edges, list_nodes, node_by_key, node_view, nodes_by_value,
    nodes_filtered, observe, ready, ready_filtered, unclaimed_filtered, unknown_kinds,
};
use crate::replay::{effective_time, genesis_event, replay};
use crate::state::{ClaimRow, Event, State, genesis};
use crate::write::{WriteOp, apply_timed_write_ops, apply_write_ops, write_ops_from_ops};
use flygraph_spec::{ClaimId, EdgeId, EventId, LogEvent, NodeId, Op, Reject};
use flygraph_store::{Repair, Store};
use std::path::Path;

pub struct Graph {
    store: Store,
    state: Option<State>,
    clock: Box<dyn Clock>,
    writable: bool,
}

pub struct GraphFail {
    pub error: CoreError,
    pub created: bool,
    pub repairs: Vec<Repair>,
}

impl Graph {
    pub fn create(dir: &Path) -> Result<Self, CoreError> {
        Self::create_with_clock(dir, SystemClock)
    }

    pub fn try_create(dir: &Path) -> Result<Self, CoreError> {
        Self::try_create_with_clock(dir, SystemClock)
    }

    pub fn create_wait(dir: &Path, wait_ms: u64) -> Result<Self, CoreError> {
        Self::create_wait_with_clock(dir, wait_ms, SystemClock)
    }

    pub fn try_create_wait(dir: &Path, wait_ms: u64) -> Result<Self, CoreError> {
        Self::try_create_wait_with_clock(dir, wait_ms, SystemClock)
    }

    pub fn open(dir: &Path) -> Result<Self, CoreError> {
        Self::open_with_clock(dir, SystemClock)
    }

    pub fn try_open(dir: &Path) -> Result<Self, CoreError> {
        Self::try_open_with_clock(dir, SystemClock)
    }

    pub fn open_wait(dir: &Path, wait_ms: u64) -> Result<Self, CoreError> {
        Self::open_wait_with_clock(dir, wait_ms, SystemClock)
    }

    pub fn open_shared(dir: &Path) -> Result<Self, CoreError> {
        Self::open_shared_with_clock(dir, SystemClock)
    }

    pub fn open_shared_wait(dir: &Path, wait_ms: u64) -> Result<Self, CoreError> {
        Self::open_shared_wait_with_clock(dir, wait_ms, SystemClock)
    }

    pub fn create_with_clock(dir: &Path, clock: impl Clock + 'static) -> Result<Self, CoreError> {
        Self::create_report(dir, clock).map_err(|fail| fail.error)
    }

    pub fn try_create_with_clock(
        dir: &Path,
        clock: impl Clock + 'static,
    ) -> Result<Self, CoreError> {
        Self::try_create_report(dir, clock).map_err(|fail| fail.error)
    }

    pub fn create_wait_with_clock(
        dir: &Path,
        wait_ms: u64,
        clock: impl Clock + 'static,
    ) -> Result<Self, CoreError> {
        Self::create_wait_report(dir, wait_ms, clock).map_err(|fail| fail.error)
    }

    pub fn try_create_wait_with_clock(
        dir: &Path,
        wait_ms: u64,
        clock: impl Clock + 'static,
    ) -> Result<Self, CoreError> {
        Self::try_create_wait_report(dir, wait_ms, clock).map_err(|fail| fail.error)
    }

    pub fn create_report(dir: &Path, clock: impl Clock + 'static) -> Result<Self, GraphFail> {
        let clock = Box::new(clock) as Box<dyn Clock>;
        let first = genesis_from_clock(clock.as_ref())?;
        let store = Store::create(dir, std::slice::from_ref(&first)).map_err(store_fail)?;
        Self::finish_report(store, clock, true)
    }

    pub fn try_create_report(dir: &Path, clock: impl Clock + 'static) -> Result<Self, GraphFail> {
        let clock = Box::new(clock) as Box<dyn Clock>;
        let first = genesis_from_clock(clock.as_ref())?;
        let store = Store::try_create(dir, std::slice::from_ref(&first)).map_err(store_fail)?;
        Self::finish_report(store, clock, true)
    }

    pub fn create_wait_report(
        dir: &Path,
        wait_ms: u64,
        clock: impl Clock + 'static,
    ) -> Result<Self, GraphFail> {
        let clock = Box::new(clock) as Box<dyn Clock>;
        let first = genesis_from_clock(clock.as_ref())?;
        let store =
            Store::create_wait(dir, std::slice::from_ref(&first), wait_ms).map_err(store_fail)?;
        Self::finish_report(store, clock, true)
    }

    pub fn try_create_wait_report(
        dir: &Path,
        wait_ms: u64,
        clock: impl Clock + 'static,
    ) -> Result<Self, GraphFail> {
        let clock = Box::new(clock) as Box<dyn Clock>;
        let first = genesis_from_clock(clock.as_ref())?;
        let store =
            Store::create_wait(dir, std::slice::from_ref(&first), wait_ms).map_err(store_fail)?;
        Self::finish_report(store, clock, true)
    }

    pub fn open_with_clock(dir: &Path, clock: impl Clock + 'static) -> Result<Self, CoreError> {
        let store = Store::open(dir).map_err(map_store)?;
        Self::finish(store, Box::new(clock), true)
    }

    pub fn try_open_with_clock(dir: &Path, clock: impl Clock + 'static) -> Result<Self, CoreError> {
        let store = Store::try_open(dir).map_err(map_store)?;
        Self::finish(store, Box::new(clock), true)
    }

    pub fn try_open_wait(dir: &Path, wait_ms: u64) -> Result<Self, CoreError> {
        Self::try_open_wait_with_clock(dir, wait_ms, SystemClock)
    }

    pub fn try_open_wait_with_clock(
        dir: &Path,
        wait_ms: u64,
        clock: impl Clock + 'static,
    ) -> Result<Self, CoreError> {
        let store = Store::open_wait(dir, wait_ms).map_err(map_store)?;
        Self::finish(store, Box::new(clock), true)
    }

    pub fn open_wait_with_clock(
        dir: &Path,
        wait_ms: u64,
        clock: impl Clock + 'static,
    ) -> Result<Self, CoreError> {
        let store = Store::open_wait(dir, wait_ms).map_err(map_store)?;
        Self::finish(store, Box::new(clock), true)
    }

    pub fn open_shared_with_clock(
        dir: &Path,
        clock: impl Clock + 'static,
    ) -> Result<Self, CoreError> {
        let store = Store::open_shared(dir).map_err(map_store)?;
        Self::finish(store, Box::new(clock), false)
    }

    pub fn open_shared_wait_with_clock(
        dir: &Path,
        wait_ms: u64,
        clock: impl Clock + 'static,
    ) -> Result<Self, CoreError> {
        let store = Store::open_shared_wait(dir, wait_ms).map_err(map_store)?;
        Self::finish(store, Box::new(clock), false)
    }

    pub fn open_report(dir: &Path, clock: impl Clock + 'static) -> Result<Self, GraphFail> {
        let store = Store::open(dir).map_err(store_fail)?;
        Self::finish_report(store, Box::new(clock), true)
    }

    pub fn try_open_report(dir: &Path, clock: impl Clock + 'static) -> Result<Self, GraphFail> {
        let store = Store::try_open(dir).map_err(store_fail)?;
        Self::finish_report(store, Box::new(clock), true)
    }

    pub fn try_open_wait_report(
        dir: &Path,
        wait_ms: u64,
        clock: impl Clock + 'static,
    ) -> Result<Self, GraphFail> {
        let store = Store::open_wait(dir, wait_ms).map_err(store_fail)?;
        Self::finish_report(store, Box::new(clock), true)
    }

    pub fn open_shared_report(dir: &Path, clock: impl Clock + 'static) -> Result<Self, GraphFail> {
        let store = Store::open_shared(dir).map_err(store_fail)?;
        Self::finish_report(store, Box::new(clock), false)
    }

    pub fn open_shared_wait_report(
        dir: &Path,
        wait_ms: u64,
        clock: impl Clock + 'static,
    ) -> Result<Self, GraphFail> {
        let store = Store::open_shared_wait(dir, wait_ms).map_err(store_fail)?;
        Self::finish_report(store, Box::new(clock), false)
    }

    fn finish(store: Store, clock: Box<dyn Clock>, writable: bool) -> Result<Self, CoreError> {
        Self::finish_report(store, clock, writable).map_err(|fail| fail.error)
    }

    fn finish_report(
        store: Store,
        clock: Box<dyn Clock>,
        writable: bool,
    ) -> Result<Self, GraphFail> {
        let created = store.created();
        let repairs = store.repairs().to_vec();
        let events: Vec<_> = store.events().cloned().collect();
        let outcome = replay(&events);
        if let Some((expected_seq, reason)) = outcome.fault {
            return Err(GraphFail {
                error: CoreError::Replay {
                    expected_seq,
                    reason,
                },
                created,
                repairs,
            });
        }
        if let Some((offset, damage)) = store.halt() {
            return Err(GraphFail {
                error: CoreError::Corrupt { offset, damage },
                created,
                repairs,
            });
        }
        if outcome.state.is_none() {
            return Err(GraphFail {
                error: CoreError::HeaderOnly,
                created,
                repairs,
            });
        }
        Ok(Self {
            store,
            state: outcome.state,
            clock,
            writable,
        })
    }

    pub fn created(&self) -> bool {
        self.store.created()
    }

    pub fn repairs(&self) -> &[Repair] {
        self.store.repairs()
    }

    pub fn write(&mut self, op: Op) -> Result<EventId, CoreError> {
        let now = self.clock.now_ms();
        self.write_at(op, now)
    }

    pub fn write_at(&mut self, op: Op, now: i64) -> Result<EventId, CoreError> {
        let ids = match self.write_batch_at(std::slice::from_ref(&op), now) {
            Ok(ids) => ids,
            Err(CoreError::BatchRejected { reject, detail, .. }) => {
                return Err(CoreError::Rejected { reject, detail });
            }
            Err(error) => return Err(error),
        };
        match ids.first() {
            Some(id) => Ok(*id),
            None => Err(CoreError::InvalidInput { code: "write" }),
        }
    }

    pub fn write_batch(&mut self, ops: &[Op]) -> Result<Vec<EventId>, CoreError> {
        let now = self.clock.now_ms();
        self.write_batch_at(ops, now)
    }

    pub fn write_batch_at(&mut self, ops: &[Op], now: i64) -> Result<Vec<EventId>, CoreError> {
        self.write_batch_ref_at(&write_ops_from_ops(ops), now, None)
    }

    pub fn write_batch_ref(&mut self, ops: &[WriteOp]) -> Result<Vec<EventId>, CoreError> {
        let now = self.clock.now_ms();
        self.write_batch_ref_at(ops, now, None)
    }

    pub fn write_batch_ref_expect(
        &mut self,
        ops: &[WriteOp],
        expect_last_id: Option<u64>,
    ) -> Result<Vec<EventId>, CoreError> {
        let now = self.clock.now_ms();
        self.write_batch_ref_at(ops, now, expect_last_id)
    }

    pub fn write_batch_ref_at(
        &mut self,
        ops: &[WriteOp],
        now: i64,
        expect_last_id: Option<u64>,
    ) -> Result<Vec<EventId>, CoreError> {
        if !self.writable {
            return Err(CoreError::ReadOnly);
        }
        if self.store.poisoned() {
            return Err(CoreError::Poisoned);
        }
        if ops.is_empty() {
            return Err(CoreError::InvalidInput { code: "batch" });
        }
        let (events, ids, next) = {
            let state = match self.state.as_ref() {
                Some(state) => state,
                None => {
                    return Err(CoreError::Replay {
                        expected_seq: 1,
                        reason: crate::replay::Reason::MissingGenesis,
                    });
                }
            };
            apply_write_ops(state, now, ops, expect_last_id)?
        };
        self.store.append(&events).map_err(map_store)?;
        self.state = Some(next);
        Ok(ids)
    }

    pub fn write_batch_timed(
        &mut self,
        ops: &[(i64, WriteOp)],
        expect_last_id: Option<u64>,
    ) -> Result<Vec<EventId>, CoreError> {
        if !self.writable {
            return Err(CoreError::ReadOnly);
        }
        if self.store.poisoned() {
            return Err(CoreError::Poisoned);
        }
        if ops.is_empty() {
            return Err(CoreError::InvalidInput { code: "batch" });
        }
        let (events, ids, next) = {
            let state = match self.state.as_ref() {
                Some(state) => state,
                None => {
                    return Err(CoreError::Replay {
                        expected_seq: 1,
                        reason: crate::replay::Reason::MissingGenesis,
                    });
                }
            };
            apply_timed_write_ops(state, ops, expect_last_id)?
        };
        self.store.append(&events).map_err(map_store)?;
        self.state = Some(next);
        Ok(ids)
    }

    pub fn state(&self) -> Option<&State> {
        self.state.as_ref()
    }

    pub fn last_id(&self) -> u64 {
        match &self.state {
            Some(state) => state.last_id(),
            None => 0,
        }
    }

    pub fn last_time(&self) -> i64 {
        match &self.state {
            Some(state) => state.last_time(),
            None => 0,
        }
    }

    pub fn now_ms(&self) -> i64 {
        self.clock.now_ms()
    }

    pub fn effective_time(&self) -> i64 {
        match &self.state {
            Some(state) => effective_time(state, self.clock.now_ms()),
            None => self.clock.now_ms(),
        }
    }

    pub fn as_of(&self, id: EventId) -> Result<State, CoreError> {
        if id.get() == 0 {
            return Err(CoreError::InvalidInput { code: "asOf" });
        }
        match &self.state {
            Some(state) => Ok(as_of(state, id.get())),
            None => Err(CoreError::NotFound {
                kind: "event",
                id: id.get(),
            }),
        }
    }

    pub fn kinds_of(&self) -> Vec<String> {
        match &self.state {
            Some(state) => kinds_of(state),
            None => Vec::new(),
        }
    }

    pub fn unknown_kinds(
        &self,
        names: &[&str],
        as_of: Option<EventId>,
    ) -> Result<Vec<String>, CoreError> {
        match as_of {
            Some(id) => {
                let state = self.as_of(id)?;
                Ok(unknown_kinds(&state, names))
            }
            None => match &self.state {
                Some(state) => Ok(unknown_kinds(state, names)),
                None => Ok(unknown_kinds(&genesis(0), names)),
            },
        }
    }

    pub fn active_nodes(&self) -> Vec<NodeView> {
        match &self.state {
            Some(state) => active_nodes(state),
            None => Vec::new(),
        }
    }

    pub fn active_edges(&self) -> Vec<EdgeView> {
        match &self.state {
            Some(state) => active_edges(state),
            None => Vec::new(),
        }
    }

    pub fn active_claims(&self, ts: i64) -> Vec<ClaimRow> {
        match &self.state {
            Some(state) => active_claims(state, ts),
            None => Vec::new(),
        }
    }

    pub fn observe(&self, ts: i64) -> Observation {
        match &self.state {
            Some(state) => observe(state, ts),
            None => Observation {
                kinds: Vec::new(),
                nodes: Vec::new(),
                edges: Vec::new(),
                claims: Vec::new(),
            },
        }
    }

    pub fn ready(&self, ts: i64) -> Vec<NodeView> {
        match &self.state {
            Some(state) => ready(state, ts),
            None => Vec::new(),
        }
    }

    pub fn ready_filtered(
        &self,
        ts: i64,
        depends_on: &[&str],
        done_kinds: &[&str],
        all_of: &[&str],
        any_of: &[&str],
        none_of: &[&str],
    ) -> Vec<NodeView> {
        match &self.state {
            Some(state) => {
                ready_filtered(state, ts, depends_on, done_kinds, all_of, any_of, none_of)
            }
            None => Vec::new(),
        }
    }

    pub fn list_nodes(&self, include_kinds: &[&str], exclude_kinds: &[&str]) -> Vec<NodeView> {
        match &self.state {
            Some(state) => list_nodes(state, include_kinds, exclude_kinds),
            None => Vec::new(),
        }
    }

    pub fn nodes_filtered(
        &self,
        all_of: &[&str],
        any_of: &[&str],
        none_of: &[&str],
        value_kind: Option<&str>,
        value: Option<&str>,
    ) -> Vec<NodeView> {
        match &self.state {
            Some(state) => nodes_filtered(state, all_of, any_of, none_of, value_kind, value),
            None => Vec::new(),
        }
    }

    pub fn nodes_by_value(&self, kind: Option<&str>, value: &str) -> Vec<NodeView> {
        match &self.state {
            Some(state) => nodes_by_value(state, kind, value),
            None => Vec::new(),
        }
    }

    pub fn node_by_key(&self, key: &str) -> Option<NodeView> {
        self.state
            .as_ref()
            .and_then(|state| node_by_key(state, key))
    }

    pub fn key_lookup(&self, key: &str) -> KeyLookup {
        match &self.state {
            Some(state) => key_lookup(state, key),
            None => KeyLookup::Missing,
        }
    }

    pub fn unclaimed_filtered(
        &self,
        ts: i64,
        include_kinds: &[&str],
        exclude_kinds: &[&str],
    ) -> Vec<NodeView> {
        match &self.state {
            Some(state) => unclaimed_filtered(state, ts, include_kinds, exclude_kinds),
            None => Vec::new(),
        }
    }

    pub fn list_edges(&self, include_kinds: &[&str]) -> Vec<EdgeView> {
        match &self.state {
            Some(state) => list_edges(state, include_kinds),
            None => Vec::new(),
        }
    }

    pub fn edges_filtered(
        &self,
        kind: Option<&str>,
        src: Option<NodeId>,
        dst: Option<NodeId>,
    ) -> Vec<EdgeView> {
        match &self.state {
            Some(state) => edges_filtered(state, kind, src, dst),
            None => Vec::new(),
        }
    }

    pub fn claims_filtered(&self, ts: i64, node: Option<NodeId>) -> Vec<ClaimRow> {
        match &self.state {
            Some(state) => claims_filtered(state, ts, node),
            None => Vec::new(),
        }
    }

    pub fn entity_type(&self, id: EventId) -> Option<EntityType> {
        match self.state.as_ref().map(|state| entity_type(state, id)) {
            Some(EntityType::Unknown) | None => None,
            Some(found) => Some(found),
        }
    }

    pub fn event(&self, id: EventId) -> Result<&Event, CoreError> {
        match self.state.as_ref().and_then(|state| event_of(state, id)) {
            Some(event) => Ok(event),
            None => Err(CoreError::NotFound {
                kind: "event",
                id: id.get(),
            }),
        }
    }

    pub fn events(&self) -> Vec<Event> {
        match &self.state {
            Some(state) => state.events().to_vec(),
            None => Vec::new(),
        }
    }

    pub fn log_events(&self) -> Vec<LogEvent> {
        self.store.events().cloned().collect()
    }

    pub fn node(&self, id: NodeId) -> Result<NodeView, CoreError> {
        match self.state.as_ref().and_then(|state| node_view(state, id)) {
            Some(view) => Ok(view),
            None => Err(CoreError::NotFound {
                kind: "node",
                id: id.get(),
            }),
        }
    }

    pub fn edge(&self, id: EdgeId) -> Result<EdgeView, CoreError> {
        match self.state.as_ref().and_then(|state| edge_view(state, id)) {
            Some(view) => Ok(view),
            None => Err(CoreError::NotFound {
                kind: "edge",
                id: id.get(),
            }),
        }
    }

    pub fn claim(&self, id: ClaimId) -> Result<&ClaimRow, CoreError> {
        match self.state.as_ref().and_then(|state| claim_of(state, id)) {
            Some(row) => Ok(row),
            None => Err(CoreError::NotFound {
                kind: "claim",
                id: id.get(),
            }),
        }
    }

    pub fn check(&self, op: &Op, now: i64) -> Result<(), CoreError> {
        let state = match &self.state {
            Some(state) => state,
            None => {
                return Err(CoreError::Replay {
                    expected_seq: 1,
                    reason: crate::replay::Reason::MissingGenesis,
                });
            }
        };
        match crate::rules::check(state, effective_time(state, now), op) {
            Some(reject) => Err(CoreError::Rejected {
                reject,
                detail: reject_detail(op, reject),
            }),
            None => Ok(()),
        }
    }
}

fn genesis_from_clock(clock: &dyn Clock) -> Result<flygraph_spec::LogEvent, GraphFail> {
    genesis_event(clock.now_ms()).map_err(|reject| GraphFail {
        error: CoreError::Rejected {
            reject,
            detail: None,
        },
        created: false,
        repairs: Vec::new(),
    })
}

fn store_fail(error: flygraph_store::StoreError) -> GraphFail {
    GraphFail {
        error: map_store(error),
        created: false,
        repairs: Vec::new(),
    }
}

pub fn export_v1_store(dir: &Path) -> Result<crate::v1::V1Export, CoreError> {
    crate::v1::export_v1_store(dir)
}

pub fn reject_of(error: &CoreError) -> Option<Reject> {
    match error {
        CoreError::Rejected { reject, .. } | CoreError::BatchRejected { reject, .. } => {
            Some(*reject)
        }
        CoreError::Replay {
            reason: crate::replay::Reason::Rejected(reject),
            ..
        } => Some(*reject),
        _ => None,
    }
}
