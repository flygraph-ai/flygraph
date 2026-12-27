use crate::rules::{apply_in_place, check};
use crate::state::{State, genesis_payload};
use flygraph_spec::{LogEvent, Op, Record, Reject, decode_record, encode_record};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    WrongSeq,
    Undecodable,
    MissingGenesis,
    RepeatedGenesis,
    Rejected(Reject),
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WrongSeq => "wrongSeq",
            Self::Undecodable => "undecodable",
            Self::MissingGenesis => "missingGenesis",
            Self::RepeatedGenesis => "repeatedGenesis",
            Self::Rejected(_) => "rejected",
        }
    }
}

impl std::fmt::Display for Reason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rejected(reject) => write!(f, "rejected {reject}"),
            other => f.write_str(other.as_str()),
        }
    }
}

impl std::error::Error for Reason {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub state: Option<State>,
    pub fault: Option<(u64, Reason)>,
}

pub fn expected_seq(state: &Option<State>) -> u64 {
    match state {
        None => 1,
        Some(current) => current.last_id() + 1,
    }
}

pub fn effective_time(state: &State, now: i64) -> i64 {
    if state.last_time() <= now {
        now
    } else {
        state.last_time()
    }
}

pub fn replay(log: &[LogEvent]) -> Outcome {
    let mut state: Option<State> = None;
    for event in log {
        if let Err(reason) = read_one(&mut state, event) {
            return Outcome {
                fault: Some((expected_seq(&state), reason)),
                state,
            };
        }
    }
    Outcome { state, fault: None }
}

fn read_one(state: &mut Option<State>, event: &LogEvent) -> Result<(), Reason> {
    if event.seq != expected_seq(state) {
        return Err(Reason::WrongSeq);
    }
    let record = match decode_record(&event.payload) {
        Ok(record) => record,
        Err(_) => return Err(Reason::Undecodable),
    };
    apply_record(state, event, record)
}

fn apply_record(state: &mut Option<State>, event: &LogEvent, record: Record) -> Result<(), Reason> {
    match record {
        Record::Genesis => apply_genesis(state, event),
        Record::Op(op) => apply_op(state, event, &op),
    }
}

fn apply_genesis(state: &mut Option<State>, event: &LogEvent) -> Result<(), Reason> {
    if state.is_some() {
        Err(Reason::RepeatedGenesis)
    } else {
        *state = Some(genesis_payload(event.timestamp, event.payload.clone()));
        Ok(())
    }
}

fn apply_op(state: &mut Option<State>, event: &LogEvent, op: &Op) -> Result<(), Reason> {
    match state {
        None => Err(Reason::MissingGenesis),
        Some(current) => apply_checked(current, event, op),
    }
}

fn apply_checked(state: &mut State, event: &LogEvent, op: &Op) -> Result<(), Reason> {
    match check(state, event.timestamp, op) {
        Some(reject) => Err(Reason::Rejected(reject)),
        None => {
            apply_in_place(state, event.timestamp, op, event.payload.clone());
            Ok(())
        }
    }
}

pub(crate) fn stage_event(state: &mut State, now: i64, op: &Op) -> Result<LogEvent, Reject> {
    let ts = effective_time(state, now);
    match check(state, ts, op) {
        Some(reject) => Err(reject),
        None => {
            let payload = encode_record(&Record::Op(op.clone())).map_err(|_| Reject::TooLarge)?;
            apply_in_place(state, ts, op, payload.clone());
            Ok(LogEvent {
                seq: state.last_id(),
                timestamp: ts,
                payload,
            })
        }
    }
}

pub fn write_event(state: &State, now: i64, op: &Op) -> Result<(LogEvent, State), Reject> {
    let mut next = state.clone();
    let event = stage_event(&mut next, now, op)?;
    Ok((event, next))
}

pub fn genesis_event(t0: i64) -> Result<LogEvent, Reject> {
    let payload = encode_record(&Record::Genesis).map_err(|_| Reject::TooLarge)?;
    Ok(LogEvent {
        seq: 1,
        timestamp: t0,
        payload,
    })
}
