use flygraph_core::{Clock, SystemClock};

pub const NOW_ENV: &str = "FLYGRAPH_NOW";

pub struct CliClock {
    fixed: Option<i64>,
}

impl CliClock {
    pub fn explicit(now_flag: Option<i64>) -> bool {
        now_flag.is_some() || std::env::var_os(NOW_ENV).is_some()
    }

    pub fn from_flag(now: Option<i64>) -> Result<Self, ()> {
        if let Some(value) = now {
            return Ok(Self { fixed: Some(value) });
        }
        match std::env::var_os(NOW_ENV) {
            None => Ok(Self { fixed: None }),
            Some(raw) => match raw.into_string() {
                Ok(text) => match text.parse::<i64>() {
                    Ok(value) => Ok(Self { fixed: Some(value) }),
                    Err(_) => Err(()),
                },
                Err(_) => Err(()),
            },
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
