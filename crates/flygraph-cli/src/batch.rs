use crate::fail::{CliResult, Fail};
use flygraph_core::{ClaimId, EdgeId, NodeId, Op};

pub fn parse_batch(text: &str) -> CliResult<Vec<Op>> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(Fail::batch_parse(None, None, "empty", "empty", false));
    }
    if trimmed.starts_with('[') {
        parse_array(trimmed)
    } else {
        parse_lines(trimmed)
    }
}

fn parse_array(text: &str) -> CliResult<Vec<Op>> {
    let value = parse_json(text, None)?;
    match value {
        Json::Array(items) => {
            let mut ops = Vec::new();
            for (index, item) in items.into_iter().enumerate() {
                ops.push(op_from_json(item, index)?);
            }
            Ok(ops)
        }
        _ => Err(Fail::batch_parse(None, None, "badType", "array", false)),
    }
}

fn parse_lines(text: &str) -> CliResult<Vec<Op>> {
    let mut ops = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let index = ops.len();
        ops.push(op_from_json(parse_json(line, Some(index))?, index)?);
    }
    if ops.is_empty() {
        return Err(Fail::batch_parse(None, None, "empty", "empty", false));
    }
    Ok(ops)
}

fn op_from_json(value: Json, index: usize) -> CliResult<Op> {
    let object = match value {
        Json::Object(fields) => fields,
        _ => {
            return Err(Fail::batch_parse(
                Some(index),
                None,
                "badType",
                "object",
                false,
            ));
        }
    };
    let op = match field_str(&object, "op") {
        Some(op) => op,
        None if field(&object, "op").is_some() => {
            return Err(batch_field(index, "op", "badType"));
        }
        None => return Err(batch_field(index, "op", "missingField")),
    };
    if !known_op(op) {
        return Err(Fail::batch_parse(
            Some(index),
            Some("op"),
            "unknownOp",
            op,
            true,
        ));
    }
    reject_unknown(&object, allowed_fields(op), index)?;
    match op {
        "addKind" => Ok(Op::AddKind {
            kind: need_str(&object, "kind", index)?,
        }),
        "retireKind" => Ok(Op::RetireKind {
            kind: need_str(&object, "kind", index)?,
        }),
        "createNode" => Ok(Op::CreateNode {
            key: opt_str(&object, "key", index)?,
            kind: need_str(&object, "kind", index)?,
            value: opt_str(&object, "value", index)?,
        }),
        "setNodeKind" => Ok(Op::SetNodeKind {
            node: NodeId::new(need_u64(&object, "node", index)?),
            kind: need_str(&object, "kind", index)?,
            value: opt_str(&object, "value", index)?,
        }),
        "unsetNodeKind" => Ok(Op::UnsetNodeKind {
            node: NodeId::new(need_u64(&object, "node", index)?),
            kind: need_str(&object, "kind", index)?,
        }),
        "retireNode" => Ok(Op::RetireNode {
            node: NodeId::new(need_u64(&object, "node", index)?),
        }),
        "createEdge" => Ok(Op::CreateEdge {
            src: NodeId::new(need_u64(&object, "src", index)?),
            dst: NodeId::new(need_u64(&object, "dst", index)?),
            kind: need_str(&object, "kind", index)?,
        }),
        "labelEdge" => Ok(Op::LabelEdge {
            edge: EdgeId::new(need_u64(&object, "edge", index)?),
            kind: need_str(&object, "kind", index)?,
        }),
        "retireEdge" => Ok(Op::RetireEdge {
            edge: EdgeId::new(need_u64(&object, "edge", index)?),
        }),
        "acquireClaim" => Ok(Op::AcquireClaim {
            node: NodeId::new(need_u64(&object, "node", index)?),
            holder: need_str(&object, "holder", index)?,
            expires_at: need_i64(&object, "expiresAt", index)?,
        }),
        "retireClaim" => Ok(Op::RetireClaim {
            claim: ClaimId::new(need_u64(&object, "claim", index)?),
        }),
        "transferClaim" => Ok(Op::TransferClaim {
            old: ClaimId::new(need_u64(&object, "claim", index)?),
            holder: need_str(&object, "holder", index)?,
            expires_at: need_i64(&object, "expiresAt", index)?,
        }),
        other => Err(Fail::batch_parse(
            Some(index),
            Some("op"),
            "unknownOp",
            other,
            true,
        )),
    }
}

fn known_op(op: &str) -> bool {
    matches!(
        op,
        "addKind"
            | "retireKind"
            | "createNode"
            | "setNodeKind"
            | "unsetNodeKind"
            | "retireNode"
            | "createEdge"
            | "labelEdge"
            | "retireEdge"
            | "acquireClaim"
            | "retireClaim"
            | "transferClaim"
    )
}

fn allowed_fields(op: &str) -> &'static [&'static str] {
    match op {
        "addKind" | "retireKind" => &["op", "kind"],
        "createNode" => &["op", "key", "kind", "value"],
        "setNodeKind" => &["op", "node", "kind", "value"],
        "unsetNodeKind" => &["op", "node", "kind"],
        "retireNode" => &["op", "node"],
        "createEdge" => &["op", "src", "dst", "kind"],
        "labelEdge" => &["op", "edge", "kind"],
        "retireEdge" => &["op", "edge"],
        "acquireClaim" => &["op", "node", "holder", "expiresAt"],
        "retireClaim" => &["op", "claim"],
        "transferClaim" => &["op", "claim", "holder", "expiresAt"],
        _ => &["op"],
    }
}

fn reject_unknown(object: &[(String, Json)], allowed: &[&str], index: usize) -> CliResult<()> {
    for (name, _) in object {
        if envelope_field(name) {
            continue;
        }
        if !allowed.iter().any(|field| *field == name) {
            return Err(batch_field(index, name, "unknownField"));
        }
    }
    Ok(())
}

fn envelope_field(name: &str) -> bool {
    matches!(name, "id" | "time" | "payload")
}

fn batch_field(index: usize, field: &str, reason: &'static str) -> Box<Fail> {
    Fail::batch_parse(Some(index), Some(field), reason, field, false)
}

fn field<'a>(object: &'a [(String, Json)], key: &str) -> Option<&'a Json> {
    object
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value)
}

fn field_str<'a>(object: &'a [(String, Json)], key: &str) -> Option<&'a str> {
    match field(object, key) {
        Some(Json::String(text)) => Some(text.as_str()),
        _ => None,
    }
}

fn need_str(object: &[(String, Json)], key: &str, index: usize) -> CliResult<String> {
    match field_str(object, key) {
        Some(text) => Ok(text.to_string()),
        None if field(object, key).is_some() => Err(batch_field(index, key, "badType")),
        None => Err(batch_field(index, key, "missingField")),
    }
}

fn opt_str(object: &[(String, Json)], key: &str, index: usize) -> CliResult<Option<String>> {
    match field(object, key) {
        Some(Json::String(text)) => Ok(Some(text.clone())),
        Some(Json::Null) | None => Ok(None),
        _ => Err(batch_field(index, key, "badType")),
    }
}

fn need_u64(object: &[(String, Json)], key: &str, index: usize) -> CliResult<u64> {
    match field(object, key) {
        Some(Json::Number(text)) => text
            .parse::<u64>()
            .map_err(|_| batch_field(index, key, "badType")),
        Some(_) => Err(batch_field(index, key, "badType")),
        None => Err(batch_field(index, key, "missingField")),
    }
}

fn need_i64(object: &[(String, Json)], key: &str, index: usize) -> CliResult<i64> {
    match field(object, key) {
        Some(Json::Number(text)) => text
            .parse::<i64>()
            .map_err(|_| batch_field(index, key, "badType")),
        Some(_) => Err(batch_field(index, key, "badType")),
        None => Err(batch_field(index, key, "missingField")),
    }
}

enum Json {
    Null,
    Bool,
    Number(String),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

fn parse_json(text: &str, op_index: Option<usize>) -> CliResult<Json> {
    let mut parser = Parser {
        bytes: text.as_bytes(),
        index: 0,
        op_index,
    };
    let value = parser.value()?;
    parser.skip_ws();
    if parser.index != parser.bytes.len() {
        return Err(parser.json_fail());
    }
    Ok(value)
}

struct Parser<'a> {
    bytes: &'a [u8],
    index: usize,
    op_index: Option<usize>,
}

impl Parser<'_> {
    fn json_fail(&self) -> Box<Fail> {
        Fail::batch_parse(self.op_index, None, "json", "json", false)
    }
}

impl Parser<'_> {
    fn value(&mut self) -> CliResult<Json> {
        self.skip_ws();
        match self.peek() {
            Some(b'n') => self.null(),
            Some(b't') | Some(b'f') => self.bool(),
            Some(b'"') => Ok(Json::String(self.string()?)),
            Some(b'[') => self.array(),
            Some(b'{') => self.object(),
            Some(b'-') | Some(b'0'..=b'9') => Ok(Json::Number(self.number()?)),
            _ => Err(self.json_fail()),
        }
    }

    fn null(&mut self) -> CliResult<Json> {
        self.expect_bytes(b"null")?;
        Ok(Json::Null)
    }

    fn bool(&mut self) -> CliResult<Json> {
        if self.starts_with(b"true") {
            self.index += 4;
            return Ok(Json::Bool);
        }
        self.expect_bytes(b"false")?;
        Ok(Json::Bool)
    }

    fn array(&mut self) -> CliResult<Json> {
        self.index += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.index += 1;
            return Ok(Json::Array(items));
        }
        loop {
            items.push(self.value()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.index += 1,
                Some(b']') => {
                    self.index += 1;
                    return Ok(Json::Array(items));
                }
                _ => return Err(self.json_fail()),
            }
        }
    }

    fn object(&mut self) -> CliResult<Json> {
        self.index += 1;
        let mut fields = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.index += 1;
            return Ok(Json::Object(fields));
        }
        loop {
            self.skip_ws();
            let key = self.string()?;
            self.skip_ws();
            self.expect_byte(b':')?;
            let value = self.value()?;
            fields.push((key, value));
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.index += 1,
                Some(b'}') => {
                    self.index += 1;
                    return Ok(Json::Object(fields));
                }
                _ => return Err(self.json_fail()),
            }
        }
    }

    fn string(&mut self) -> CliResult<String> {
        self.expect_byte(b'"')?;
        let mut out = String::new();
        while let Some(byte) = self.peek() {
            self.index += 1;
            match byte {
                b'"' => return Ok(out),
                b'\\' => out.push(self.escape()?),
                _ => {
                    let start = self.index - 1;
                    let width = utf8_width(byte);
                    push_utf8(&mut out, self.bytes, start, self.op_index)?;
                    self.index = start + width;
                }
            }
        }
        Err(self.json_fail())
    }

    fn escape(&mut self) -> CliResult<char> {
        match self.peek() {
            Some(b'"') => self.take_char('"'),
            Some(b'\\') => self.take_char('\\'),
            Some(b'/') => self.take_char('/'),
            Some(b'b') => self.take_char('\u{08}'),
            Some(b'f') => self.take_char('\u{0C}'),
            Some(b'n') => self.take_char('\n'),
            Some(b'r') => self.take_char('\r'),
            Some(b't') => self.take_char('\t'),
            Some(b'u') => self.unicode(),
            _ => Err(self.json_fail()),
        }
    }

    fn take_char(&mut self, ch: char) -> CliResult<char> {
        self.index += 1;
        Ok(ch)
    }

    fn unicode(&mut self) -> CliResult<char> {
        let code = self.hex_escape()?;
        if (0xD800..=0xDBFF).contains(&code) {
            return self.surrogate_pair(code);
        }
        if (0xDC00..=0xDFFF).contains(&code) {
            return Err(self.json_fail());
        }
        char::from_u32(code).ok_or_else(|| self.json_fail())
    }

    fn hex_escape(&mut self) -> CliResult<u32> {
        self.index += 1;
        if self.index + 4 > self.bytes.len() {
            return Err(self.json_fail());
        }
        let hex = std::str::from_utf8(&self.bytes[self.index..self.index + 4])
            .map_err(|_| self.json_fail())?;
        let code = u32::from_str_radix(hex, 16).map_err(|_| self.json_fail())?;
        self.index += 4;
        Ok(code)
    }

    fn surrogate_pair(&mut self, high: u32) -> CliResult<char> {
        self.expect_byte(b'\\')?;
        if self.peek() != Some(b'u') {
            return Err(self.json_fail());
        }
        let low = self.hex_escape()?;
        if !(0xDC00..=0xDFFF).contains(&low) {
            return Err(self.json_fail());
        }
        let scalar = 0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00);
        char::from_u32(scalar).ok_or_else(|| self.json_fail())
    }

    fn number(&mut self) -> CliResult<String> {
        let start = self.index;
        if self.peek() == Some(b'-') {
            self.index += 1;
        }
        let digits = self.index;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.index += 1;
        }
        if self.index == digits {
            return Err(self.json_fail());
        }
        match std::str::from_utf8(&self.bytes[start..self.index]) {
            Ok(text) => Ok(text.to_string()),
            Err(_) => Err(self.json_fail()),
        }
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.index += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.index).copied()
    }

    fn starts_with(&self, text: &[u8]) -> bool {
        self.bytes[self.index..].starts_with(text)
    }

    fn expect_bytes(&mut self, text: &[u8]) -> CliResult<()> {
        if self.starts_with(text) {
            self.index += text.len();
            Ok(())
        } else {
            Err(self.json_fail())
        }
    }

    fn expect_byte(&mut self, want: u8) -> CliResult<()> {
        if self.peek() == Some(want) {
            self.index += 1;
            Ok(())
        } else {
            Err(self.json_fail())
        }
    }
}

fn push_utf8(
    out: &mut String,
    bytes: &[u8],
    start: usize,
    op_index: Option<usize>,
) -> CliResult<()> {
    let width = utf8_width(bytes[start]);
    if start + width > bytes.len() {
        return Err(Fail::batch_parse(op_index, None, "json", "json", false));
    }
    match std::str::from_utf8(&bytes[start..start + width]) {
        Ok(text) => {
            out.push_str(text);
            Ok(())
        }
        Err(_) => Err(Fail::batch_parse(op_index, None, "json", "json", false)),
    }
}

fn utf8_width(byte: u8) -> usize {
    if byte < 0x80 {
        1
    } else if byte < 0xE0 {
        2
    } else if byte < 0xF0 {
        3
    } else {
        4
    }
}
