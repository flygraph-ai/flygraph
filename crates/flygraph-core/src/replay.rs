use crate::rules::step;
use crate::state::{State, genesis};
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
        match read_one(&state, event) {
            Err(reason) => {
                return Outcome {
                    fault: Some((expected_seq(&state), reason)),
                    state,
                };
            }
            Ok(next) => state = Some(next),
        }
    }
    Outcome { state, fault: None }
}

fn read_one(state: &Option<State>, event: &LogEvent) -> Result<State, Reason> {
    if event.seq != expected_seq(state) {
        return Err(Reason::WrongSeq);
    }
    match (decode_record(&event.payload), state) {
        (Err(_), _) => Err(Reason::Undecodable),
        (Ok(Record::Genesis), None) => Ok(genesis(event.timestamp)),
        (Ok(Record::Genesis), Some(_)) => Err(Reason::RepeatedGenesis),
        (Ok(Record::Op(_)), None) => Err(Reason::MissingGenesis),
        (Ok(Record::Op(op)), Some(current)) => match step(current, event.timestamp, &op) {
            Ok(next) => Ok(next),
            Err(reject) => Err(Reason::Rejected(reject)),
        },
    }
}

pub fn write_event(state: &State, now: i64, op: &Op) -> Result<(LogEvent, State), Reject> {
    let ts = effective_time(state, now);
    let next = step(state, ts, op)?;
    let payload = encode_record(&Record::Op(op.clone())).map_err(|_| Reject::TooLarge)?;
    Ok((
        LogEvent {
            seq: next.last_id(),
            timestamp: ts,
            payload,
        },
        next,
    ))
}

pub fn genesis_event(t0: i64) -> Result<LogEvent, Reject> {
    let payload = encode_record(&Record::Genesis).map_err(|_| Reject::TooLarge)?;
    Ok(LogEvent {
        seq: 1,
        timestamp: t0,
        payload,
    })
}
