use crate::clock::{Clock, SystemClock};
use crate::error::{CoreError, map_store};
use crate::observe::{
    EdgeView, EntityType, NodeView, Observation, active_claims, active_edges, active_nodes, as_of,
    claim_of, edge_view, entity_type, event_of, kinds_of, list_edges, list_nodes, node_view,
    observe, ready, ready_filtered, unclaimed_filtered, unknown_kinds,
};
use crate::replay::{effective_time, genesis_event, replay, write_event};
use crate::state::{ClaimRow, Event, State, genesis};
use flygraph_spec::{ClaimId, EdgeId, EventId, NodeId, Op, Reject};
use flygraph_store::Store;
use std::path::Path;

pub struct Graph {
    store: Store,
    state: Option<State>,
    clock: Box<dyn Clock>,
    writable: bool,
}

impl Graph {
    pub fn open(dir: &Path) -> Result<Self, CoreError> {
        Self::open_with_clock(dir, SystemClock)
    }

    pub fn try_open(dir: &Path) -> Result<Self, CoreError> {
        Self::try_open_with_clock(dir, SystemClock)
    }

    pub fn open_shared(dir: &Path) -> Result<Self, CoreError> {
        Self::open_shared_with_clock(dir, SystemClock)
    }

    pub fn open_with_clock(dir: &Path, clock: impl Clock + 'static) -> Result<Self, CoreError> {
        let store = Store::open(dir).map_err(map_store)?;
        Self::finish(store, Box::new(clock), true)
    }

    pub fn try_open_with_clock(dir: &Path, clock: impl Clock + 'static) -> Result<Self, CoreError> {
        let store = Store::try_open(dir).map_err(map_store)?;
        Self::finish(store, Box::new(clock), true)
    }

    pub fn open_shared_with_clock(
        dir: &Path,
        clock: impl Clock + 'static,
    ) -> Result<Self, CoreError> {
        let store = Store::open_shared(dir).map_err(map_store)?;
        Self::finish(store, Box::new(clock), false)
    }

    fn finish(store: Store, clock: Box<dyn Clock>, writable: bool) -> Result<Self, CoreError> {
        let events: Vec<_> = store.events().cloned().collect();
        let outcome = replay(&events);
        if let Some((expected_seq, reason)) = outcome.fault {
            return Err(CoreError::Replay {
                expected_seq,
                reason,
            });
        }
        if let Some((offset, damage)) = store.halt() {
            return Err(CoreError::Corrupt { offset, damage });
        }
        let mut graph = Self {
            store,
            state: outcome.state,
            clock,
            writable,
        };
        if graph.state.is_none() && writable {
            graph.write_genesis()?;
        }
        Ok(graph)
    }

    fn write_genesis(&mut self) -> Result<(), CoreError> {
        let ts = self.clock.now_ms();
        let event = genesis_event(ts).map_err(CoreError::Rejected)?;
        self.store
            .append(std::slice::from_ref(&event))
            .map_err(map_store)?;
        self.state = Some(genesis(ts));
        Ok(())
    }

    pub fn write(&mut self, op: Op) -> Result<EventId, CoreError> {
        let now = self.clock.now_ms();
        self.write_at(op, now)
    }

    pub fn write_at(&mut self, op: Op, now: i64) -> Result<EventId, CoreError> {
        if !self.writable {
            return Err(CoreError::ReadOnly);
        }
        if self.store.poisoned() {
            return Err(CoreError::Poisoned);
        }
        let state = match &self.state {
            Some(state) => state,
            None => {
                return Err(CoreError::Replay {
                    expected_seq: 1,
                    reason: crate::replay::Reason::MissingGenesis,
                });
            }
        };
        let (event, next) = write_event(state, now, &op).map_err(CoreError::Rejected)?;
        self.store
            .append(std::slice::from_ref(&event))
            .map_err(map_store)?;
        let id = EventId::new(event.seq);
        self.state = Some(next);
        Ok(id)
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
        include_kinds: &[&str],
        exclude_kinds: &[&str],
    ) -> Vec<NodeView> {
        match &self.state {
            Some(state) => ready_filtered(state, ts, depends_on, include_kinds, exclude_kinds),
            None => Vec::new(),
        }
    }

    pub fn list_nodes(&self, include_kinds: &[&str], exclude_kinds: &[&str]) -> Vec<NodeView> {
        match &self.state {
            Some(state) => list_nodes(state, include_kinds, exclude_kinds),
            None => Vec::new(),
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

    pub fn entity_type(&self, id: EventId) -> Option<EntityType> {
        self.state.as_ref().and_then(|state| entity_type(state, id))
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
            Some(reject) => Err(CoreError::Rejected(reject)),
            None => Ok(()),
        }
    }
}

pub fn reject_of(error: &CoreError) -> Option<Reject> {
    match error {
        CoreError::Rejected(reject) => Some(*reject),
        CoreError::Replay {
            reason: crate::replay::Reason::Rejected(reject),
            ..
        } => Some(*reject),
        _ => None,
    }
}
