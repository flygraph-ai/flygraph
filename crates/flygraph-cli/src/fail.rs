use crate::json::{escape, object, string_list, u64_text};
use flygraph_core::{Category, CoreError, Reason};

pub type CliResult<T> = Result<T, Box<Fail>>;

pub const BATCH_OPS: &[&str] = &[
    "addKind",
    "retireKind",
    "createNode",
    "setNodeKind",
    "unsetNodeKind",
    "retireNode",
    "createEdge",
    "labelEdge",
    "retireEdge",
    "acquireClaim",
    "retireClaim",
    "transferClaim",
];

pub struct Fail {
    pub exit: u8,
    pub category: &'static str,
    pub code: String,
    pub message: String,
    pub expected_seq: Option<u64>,
    pub reason: Option<String>,
    pub reject: Option<String>,
    pub offset: Option<u64>,
    pub damage: Option<String>,
    pub kind: Option<String>,
    pub id: Option<u64>,
    pub key: Option<String>,
    pub kind_name: Option<String>,
    pub actual_type: Option<&'static str>,
    pub valid_flags: Option<Vec<&'static str>>,
    pub hint: Option<String>,
    pub unknown_kinds: Option<Vec<String>>,
    pub op_index: Option<u64>,
    pub field: Option<String>,
    pub valid_ops: Option<Vec<&'static str>>,
    pub expected_last_id: Option<u64>,
    pub last_id: Option<u64>,
    pub detail: Option<String>,
    pub created: Option<bool>,
    pub repairs: Option<Vec<flygraph_core::Repair>>,
}

impl Fail {
    pub fn usage(code: &'static str, message: &str) -> Box<Self> {
        Box::new(Self::usage_inner(code, message))
    }

    pub fn usage_flags(code: &'static str, message: &str, flags: &[&'static str]) -> Box<Self> {
        let mut fail = Self::usage_inner(code, message);
        fail.valid_flags = Some(flags.to_vec());
        Box::new(fail)
    }

    pub fn usage_hint(code: &'static str, message: &str, hint: &str) -> Box<Self> {
        let mut fail = Self::usage_inner(code, message);
        fail.hint = Some(String::from(hint));
        Box::new(fail)
    }

    pub fn batch_parse(
        index: Option<usize>,
        field: Option<&str>,
        reason: &'static str,
        message: &str,
        valid_ops: bool,
    ) -> Box<Self> {
        let mut fail = Self::usage_inner("batch", message);
        fail.reason = Some(String::from(reason));
        fail.op_index = index.map(|value| value as u64);
        fail.field = field.map(String::from);
        if valid_ops {
            fail.valid_ops = Some(BATCH_OPS.to_vec());
        }
        Box::new(fail)
    }

    fn usage_inner(code: &'static str, message: &str) -> Self {
        Self {
            exit: Category::InvalidInput.exit_code() as u8,
            category: Category::InvalidInput.as_str(),
            code: String::from(code),
            message: String::from(message),
            expected_seq: None,
            reason: None,
            reject: None,
            offset: None,
            damage: None,
            kind: None,
            id: None,
            key: None,
            kind_name: None,
            actual_type: None,
            valid_flags: None,
            hint: None,
            unknown_kinds: None,
            op_index: None,
            field: None,
            valid_ops: None,
            expected_last_id: None,
            last_id: None,
            detail: None,
            created: None,
            repairs: None,
        }
    }

    pub fn missing_key(key: &str) -> Box<Self> {
        let mut fail = Self::from_core_inner(CoreError::NotFound { kind: "key", id: 0 });
        fail.id = None;
        fail.kind = Some(String::from("key"));
        fail.key = Some(String::from(key));
        fail.message = format!("notFound key {key}");
        Box::new(fail)
    }

    pub fn retired_key(key: &str, id: u64) -> Box<Self> {
        let mut fail = Self::from_core_inner(CoreError::NotFound { kind: "key", id });
        fail.kind = Some(String::from("key"));
        fail.key = Some(String::from(key));
        fail.message = format!("notFound key {key}");
        fail.set_actual_type("retiredNode");
        Box::new(fail)
    }

    pub fn from_core(error: CoreError) -> Box<Self> {
        Box::new(Self::from_core_inner(error))
    }

    fn from_core_inner(error: CoreError) -> Self {
        if let Some((key, retired)) = error.key_error() {
            let mut fail = match retired {
                Some(id) => Self::retired_key(key, id),
                None => Self::missing_key(key),
            };
            fail.op_index = error.batch_index().map(|index| index as u64);
            return *fail;
        }
        if let CoreError::BatchRef { index, field, code } = error {
            return *Self::batch_parse(Some(index), Some(field), code, field, true);
        }
        let category = error.category();
        let mut fail = Self {
            exit: category.exit_code() as u8,
            category: category.as_str(),
            code: String::from(error.code()),
            message: error.to_string(),
            expected_seq: error.expected_seq(),
            reason: None,
            reject: None,
            offset: None,
            damage: None,
            kind: None,
            id: None,
            key: None,
            kind_name: None,
            actual_type: None,
            valid_flags: None,
            hint: None,
            unknown_kinds: None,
            op_index: error.batch_index().map(|index| index as u64),
            field: error.batch_ref_field().map(String::from),
            valid_ops: None,
            expected_last_id: None,
            last_id: None,
            detail: error.detail().map(String::from),
            created: None,
            repairs: None,
        };
        fill_core_fields(&mut fail, &error);
        fail
    }

    pub fn unknown_kinds(kinds: Vec<String>) -> Box<Self> {
        Box::new(Self {
            exit: Category::NotFound.exit_code() as u8,
            category: Category::NotFound.as_str(),
            code: String::from("notFound"),
            message: String::from("notFound unknownKinds"),
            expected_seq: None,
            reason: None,
            reject: None,
            offset: None,
            damage: None,
            kind: None,
            id: None,
            key: None,
            kind_name: None,
            actual_type: None,
            valid_flags: None,
            hint: None,
            unknown_kinds: Some(kinds),
            op_index: None,
            field: None,
            valid_ops: None,
            expected_last_id: None,
            last_id: None,
            detail: None,
            created: None,
            repairs: None,
        })
    }

    pub fn set_actual_type(&mut self, actual: &'static str) {
        self.actual_type = Some(actual);
        self.message = format!("{} actualType {actual}", self.message);
    }

    pub fn set_hint(&mut self, hint: &str) {
        self.hint = Some(String::from(hint));
        if !self.message.contains(hint) {
            self.message = format!("{} {hint}", self.message);
        }
    }

    pub fn json(&self) -> String {
        let mut fields = vec![
            ("ok", String::from("false")),
            ("category", escape(self.category)),
            ("code", escape(&self.code)),
            ("exit", u64_text(u64::from(self.exit))),
            ("message", escape(&self.message)),
        ];
        push_opt_u64(&mut fields, "expectedSeq", self.expected_seq);
        push_opt_str(&mut fields, "reason", self.reason.as_deref());
        push_opt_str(&mut fields, "reject", self.reject.as_deref());
        push_opt_u64(&mut fields, "offset", self.offset);
        push_opt_str(&mut fields, "damage", self.damage.as_deref());
        push_opt_str(&mut fields, "kind", self.kind.as_deref());
        push_opt_u64(&mut fields, "id", self.id);
        push_opt_str(&mut fields, "key", self.key.as_deref());
        push_opt_str(&mut fields, "kindName", self.kind_name.as_deref());
        push_opt_str(&mut fields, "actualType", self.actual_type);
        if let Some(flags) = &self.valid_flags {
            let items: Vec<String> = flags.iter().map(|flag| String::from(*flag)).collect();
            fields.push(("validFlags", string_list(&items)));
        }
        push_opt_str(&mut fields, "hint", self.hint.as_deref());
        if let Some(kinds) = &self.unknown_kinds {
            fields.push(("unknownKinds", string_list(kinds)));
        }
        push_opt_u64(&mut fields, "opIndex", self.op_index);
        push_opt_str(&mut fields, "field", self.field.as_deref());
        if let Some(ops) = &self.valid_ops {
            let items: Vec<String> = ops.iter().map(|op| String::from(*op)).collect();
            fields.push(("validOps", string_list(&items)));
        }
        push_opt_u64(&mut fields, "expectedLastId", self.expected_last_id);
        push_opt_u64(&mut fields, "lastId", self.last_id);
        push_opt_str(&mut fields, "detail", self.detail.as_deref());
        if let Some(created) = self.created {
            fields.push(("created", crate::json::bool_text(created)));
        }
        if let Some(repairs) = &self.repairs {
            fields.push(("repairs", crate::emit::repairs_json(repairs)));
        }
        object(&fields)
    }

    pub fn set_lifecycle(&mut self, created: Option<bool>, repairs: Vec<flygraph_core::Repair>) {
        self.created = created;
        self.repairs = Some(repairs);
    }
}

fn fill_core_fields(fail: &mut Fail, error: &CoreError) {
    if let Some(reason) = error.reason() {
        fail.reason = Some(String::from(reason.as_str()));
        if let Reason::Rejected(reject) = reason {
            fail.reject = Some(String::from(reject.as_str()));
        }
    }
    match error {
        CoreError::NotFound { kind, id } => {
            fail.kind = Some(String::from(*kind));
            fail.id = Some(*id);
        }
        CoreError::HeaderOnly => {
            fail.kind = Some(String::from("store"));
            fail.id = Some(0);
        }
        CoreError::Corrupt { offset, damage } => {
            fail.offset = Some(*offset);
            fail.damage = Some(String::from(damage.as_str()));
        }
        CoreError::Rejected { reject, .. } | CoreError::BatchRejected { reject, .. } => {
            fail.reject = Some(String::from(reject.as_str()));
        }
        CoreError::LastIdMismatch { expected, actual } => {
            fail.expected_last_id = Some(*expected);
            fail.last_id = Some(*actual);
        }
        _ => {}
    }
    apply_reject_detail(fail, error);
}

fn apply_reject_detail(fail: &mut Fail, error: &CoreError) {
    if let Some(name) = error.reject_kind_name() {
        fail.kind_name = Some(String::from(name));
        fail.message = format!("{} {name}", error.code());
    }
    if let Some(key) = error.reject_key() {
        fail.key = Some(String::from(key));
        fail.message = format!("{} {key}", error.code());
    }
}

fn push_opt_u64(fields: &mut Vec<(&'static str, String)>, key: &'static str, value: Option<u64>) {
    if let Some(number) = value {
        fields.push((key, u64_text(number)));
    }
}

fn push_opt_str(fields: &mut Vec<(&'static str, String)>, key: &'static str, value: Option<&str>) {
    if let Some(text) = value {
        fields.push((key, escape(text)));
    }
}

pub fn io_fail() -> Box<Fail> {
    Fail::from_core(CoreError::Io { op: "stdio" })
}
