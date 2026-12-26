use flygraph_core::{Clock, SystemClock};

pub const NOW_ENV: &str = "FLYGRAPH_NOW";

pub struct CliClock {
    fixed: Option<i64>,
}

impl CliClock {
    pub fn from_flag(now: Option<i64>) -> Result<Self, ()> {
        if let Some(value) = now {
            return Ok(Self { fixed: Some(value) });
        }
        match std::env::var(NOW_ENV) {
            Ok(text) => match text.parse::<i64>() {
                Ok(value) => Ok(Self { fixed: Some(value) }),
                Err(_) => Err(()),
            },
            Err(_) => Ok(Self { fixed: None }),
        }
    }
}

impl Clock for CliClock {
    fn now_ms(&self) -> i64 {
        match self.fixed {
            Some(now) => now,
            None => SystemClock.now_ms(),
        }
    }
}
