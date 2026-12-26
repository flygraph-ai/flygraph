pub fn escape(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        push_escaped(&mut out, ch);
    }
    out.push('"');
    out
}

fn push_escaped(out: &mut String, ch: char) {
    match ch {
        '"' => out.push_str("\\\""),
        '\\' => out.push_str("\\\\"),
        '\u{08}' => out.push_str("\\b"),
        '\u{0C}' => out.push_str("\\f"),
        '\n' => out.push_str("\\n"),
        '\r' => out.push_str("\\r"),
        '\t' => out.push_str("\\t"),
        c if c.is_control() => push_hex(out, c),
        c => out.push(c),
    }
}

fn push_hex(out: &mut String, ch: char) {
    out.push_str("\\u");
    let code = ch as u32;
    push_nibble(out, (code >> 12) & 0xF);
    push_nibble(out, (code >> 8) & 0xF);
    push_nibble(out, (code >> 4) & 0xF);
    push_nibble(out, code & 0xF);
}

fn push_nibble(out: &mut String, value: u32) {
    let digit = match value {
        0..=9 => b'0' + value as u8,
        _ => b'a' + (value as u8 - 10),
    };
    out.push(digit as char);
}

pub fn object(fields: &[(&str, String)]) -> String {
    let mut out = String::from("{");
    for (index, (key, value)) in fields.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&escape(key));
        out.push(':');
        out.push_str(value);
    }
    out.push('}');
    out
}

pub fn array(items: &[String]) -> String {
    let mut out = String::from("[");
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(item);
    }
    out.push(']');
    out
}

pub fn u64_text(value: u64) -> String {
    value.to_string()
}

pub fn i64_text(value: i64) -> String {
    value.to_string()
}

pub fn bool_text(value: bool) -> String {
    if value {
        String::from("true")
    } else {
        String::from("false")
    }
}

pub fn null() -> String {
    String::from("null")
}

pub fn opt_string(value: &Option<String>) -> String {
    match value {
        Some(text) => escape(text),
        None => null(),
    }
}

pub fn string_list(items: &[String]) -> String {
    let encoded: Vec<String> = items.iter().map(|item| escape(item)).collect();
    array(&encoded)
}
