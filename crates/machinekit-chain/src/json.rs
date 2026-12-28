//! A small bounded reader of one JSON document held in UTF-8.

use std::collections::BTreeSet;

use machinekit_core::{Budget, Error, Limits, Result};

/// Nesting is read by recursion, so it is bounded here whatever [`Limits::max_depth`] allows.
const STACK_DEPTH: u32 = 128;

/// One JSON value.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Value {
    Null,
    Bool(bool),
    /// The number as written.
    Number(String),
    String(String),
    Array(Vec<Value>),
    /// Members in input order. No name occurs twice.
    Object(Vec<(String, Value)>),
}

/// Reads exactly one value, with an optional UTF-8 byte order mark before it and whitespace around it.
pub(crate) fn parse(bytes: &[u8], budget: &mut Budget) -> Result<Value> {
    let limits = *budget.limits();
    let length = bytes.len() as u64;
    if length > limits.max_input {
        return Err(Error::Limit {
            limit: "max_input",
            value: length,
            max: limits.max_input,
        });
    }
    let mut reader = Reader {
        bytes,
        pos: 0,
        depth: 0,
        limits,
    };
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return Err(reader.invalid("encoding", "UTF-16; the export must be UTF-8"));
    }
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        reader.pos = 3;
    }
    let value = reader.value(budget)?;
    reader.space();
    if reader.pos < bytes.len() {
        return Err(reader.invalid("document", "text after the value"));
    }
    Ok(value)
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: u32,
    limits: Limits,
}

impl Reader<'_> {
    fn invalid(&self, field: &'static str, reason: &'static str) -> Error {
        Error::Invalid {
            field,
            offset: self.pos as u64,
            reason,
        }
    }

    fn truncated(&self, field: &'static str) -> Error {
        Error::Truncated {
            field,
            offset: self.pos as u64,
            need: 1,
            have: 0,
        }
    }

    fn space(&mut self) {
        while matches!(self.bytes.get(self.pos), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.pos += 1;
        }
    }

    fn peek(&self, field: &'static str) -> Result<u8> {
        self.bytes
            .get(self.pos)
            .copied()
            .ok_or_else(|| self.truncated(field))
    }

    fn next(&mut self, field: &'static str) -> Result<u8> {
        let byte = self.peek(field)?;
        self.pos += 1;
        Ok(byte)
    }

    fn value(&mut self, budget: &mut Budget) -> Result<Value> {
        self.space();
        match self.peek("value")? {
            b'n' => self.word(b"null", Value::Null),
            b't' => self.word(b"true", Value::Bool(true)),
            b'f' => self.word(b"false", Value::Bool(false)),
            b'"' => Ok(Value::String(self.string(budget)?)),
            b'-' | b'0'..=b'9' => self.number(budget),
            b'[' => self.nested(budget, Self::array),
            b'{' => self.nested(budget, Self::object),
            _ => Err(self.invalid("value", "not the start of a value")),
        }
    }

    fn nested(
        &mut self,
        budget: &mut Budget,
        read: fn(&mut Self, &mut Budget) -> Result<Value>,
    ) -> Result<Value> {
        if self.depth >= STACK_DEPTH {
            return Err(Error::Limit {
                limit: "max_depth",
                value: u64::from(self.depth) + 1,
                max: u64::from(STACK_DEPTH),
            });
        }
        budget.nested(|budget| {
            self.depth += 1;
            let value = read(self, budget);
            self.depth -= 1;
            value
        })
    }

    fn word(&mut self, word: &[u8], value: Value) -> Result<Value> {
        for &expected in word {
            if self.peek("literal")? != expected {
                return Err(self.invalid("literal", "not null, true or false"));
            }
            self.pos += 1;
        }
        Ok(value)
    }

    fn digits(&mut self) -> Result<()> {
        if !self.peek("number")?.is_ascii_digit() {
            return Err(self.invalid("number", "digit expected"));
        }
        while self.bytes.get(self.pos).is_some_and(u8::is_ascii_digit) {
            self.pos += 1;
        }
        Ok(())
    }

    fn number(&mut self, budget: &mut Budget) -> Result<Value> {
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        if self.peek("number")? == b'0' {
            self.pos += 1;
        } else {
            self.digits()?;
        }
        if self.bytes.get(self.pos) == Some(&b'.') {
            self.pos += 1;
            self.digits()?;
        }
        if matches!(self.bytes.get(self.pos), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.bytes.get(self.pos), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            self.digits()?;
        }
        let text = &self.bytes[start..self.pos];
        budget.charge(text.len() as u64)?;
        // Only ASCII was accepted above.
        Ok(Value::Number(String::from_utf8_lossy(text).into_owned()))
    }

    fn hex4(&mut self) -> Result<u32> {
        let mut out = 0;
        for _ in 0..4 {
            let digit = char::from(self.peek("escape")?)
                .to_digit(16)
                .ok_or_else(|| self.invalid("escape", "hex digit expected"))?;
            self.pos += 1;
            out = out * 16 + digit;
        }
        Ok(out)
    }

    fn escape(&mut self) -> Result<char> {
        Ok(match self.next("escape")? {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let mut code = self.hex4()?;
                if (0xD800..0xDC00).contains(&code) {
                    if self.next("escape")? != b'\\' || self.next("escape")? != b'u' {
                        return Err(self.invalid("escape", "unpaired surrogate"));
                    }
                    let low = self.hex4()?;
                    if !(0xDC00..0xE000).contains(&low) {
                        return Err(self.invalid("escape", "unpaired surrogate"));
                    }
                    code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                }
                char::from_u32(code).ok_or_else(|| self.invalid("escape", "unpaired surrogate"))?
            }
            _ => return Err(self.invalid("escape", "unknown escape")),
        })
    }

    /// A string. The cursor is on its opening quote.
    fn string(&mut self, budget: &mut Budget) -> Result<String> {
        self.pos += 1;
        let mut out = Vec::new();
        loop {
            let byte = self.next("string")?;
            let mut utf8 = [0; 4];
            let piece: &[u8] = match byte {
                b'"' => break,
                b'\\' => self.escape()?.encode_utf8(&mut utf8).as_bytes(),
                0..=0x1F => return Err(self.invalid("string", "unescaped control character")),
                _ => {
                    utf8[0] = byte;
                    &utf8[..1]
                }
            };
            let length = (out.len() + piece.len()) as u64;
            if length > self.limits.max_alloc {
                return Err(Error::Limit {
                    limit: "max_alloc",
                    value: length,
                    max: self.limits.max_alloc,
                });
            }
            budget.charge(piece.len() as u64)?;
            out.try_reserve(piece.len())
                .map_err(|_| self.invalid("string", "not enough memory"))?;
            out.extend_from_slice(piece);
        }
        String::from_utf8(out).map_err(|_| self.invalid("string", "not UTF-8"))
    }

    fn push<T>(&self, budget: &mut Budget, list: &mut Vec<T>, item: T) -> Result<()> {
        let count = list.len() as u64 + 1;
        if count > self.limits.max_count {
            return Err(Error::Limit {
                limit: "max_count",
                value: count,
                max: self.limits.max_count,
            });
        }
        budget.charge_items::<T>(1)?;
        list.try_reserve(1)
            .map_err(|_| self.invalid("collection", "not enough memory"))?;
        list.push(item);
        Ok(())
    }

    /// After an item: true on a comma, false on `close`.
    fn more(&mut self, field: &'static str, close: u8) -> Result<bool> {
        self.space();
        match self.peek(field)? {
            b',' => {
                self.pos += 1;
                Ok(true)
            }
            byte if byte == close => {
                self.pos += 1;
                Ok(false)
            }
            _ => Err(self.invalid(field, "comma or closing bracket expected")),
        }
    }

    fn array(&mut self, budget: &mut Budget) -> Result<Value> {
        self.pos += 1;
        let mut items = Vec::new();
        self.space();
        if self.peek("array")? == b']' {
            self.pos += 1;
            return Ok(Value::Array(items));
        }
        loop {
            let item = self.value(budget)?;
            self.push(budget, &mut items, item)?;
            if !self.more("array", b']')? {
                return Ok(Value::Array(items));
            }
        }
    }

    fn object(&mut self, budget: &mut Budget) -> Result<Value> {
        self.pos += 1;
        let mut members = Vec::new();
        let mut names = BTreeSet::new();
        self.space();
        if self.peek("object")? == b'}' {
            self.pos += 1;
            return Ok(Value::Object(members));
        }
        loop {
            self.space();
            if self.peek("object")? != b'"' {
                return Err(self.invalid("object", "member name expected"));
            }
            let name = self.string(budget)?;
            budget.charge(name.len() as u64)?;
            if !names.insert(name.clone()) {
                return Err(self.invalid("object", "member name occurs twice"));
            }
            self.space();
            if self.peek("object")? != b':' {
                return Err(self.invalid("object", "colon expected"));
            }
            self.pos += 1;
            let value = self.value(budget)?;
            self.push(budget, &mut members, (name, value))?;
            if !self.more("object", b'}')? {
                return Ok(Value::Object(members));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(bytes: &[u8], limits: &Limits) -> Result<Value> {
        super::parse(bytes, &mut Budget::new(limits))
    }

    fn read(text: &str) -> Result<Value> {
        parse(text.as_bytes(), &Limits::default())
    }

    fn string(text: &str) -> Value {
        Value::String(text.to_owned())
    }

    const SAMPLE: &str =
        "{\"a\":[null,true,false,-1.5e+3,0],\"b\":\"x\\\\\\\"\\/\\u00e9\\ud83d\\ude00é\",\"c\":{}}";

    #[test]
    fn values_and_escapes() {
        assert_eq!(
            read(SAMPLE),
            Ok(Value::Object(vec![
                (
                    "a".to_owned(),
                    Value::Array(vec![
                        Value::Null,
                        Value::Bool(true),
                        Value::Bool(false),
                        Value::Number("-1.5e+3".to_owned()),
                        Value::Number("0".to_owned()),
                    ])
                ),
                ("b".to_owned(), string("x\\\"/é😀é")),
                ("c".to_owned(), Value::Object(Vec::new())),
            ]))
        );
        assert_eq!(read("\u{feff} [] \r\n"), Ok(Value::Array(Vec::new())));
    }

    #[test]
    fn every_prefix_is_refused_and_no_bit_flip_panics() {
        let bytes = SAMPLE.as_bytes();
        for end in 0..bytes.len() {
            assert!(
                parse(&bytes[..end], &Limits::default()).is_err(),
                "prefix {end}"
            );
        }
        for at in 0..bytes.len() {
            for bit in 0..8 {
                let mut flipped = bytes.to_vec();
                flipped[at] ^= 1 << bit;
                let _ = parse(&flipped, &Limits::default());
            }
        }
    }

    #[test]
    fn malformed_text_is_refused() {
        for text in [
            "[1,]",
            "[1 2]",
            "{\"a\" 1}",
            "{a:1}",
            "{\"a\":1,\"a\":2}",
            "01",
            "1.",
            "-",
            "nul!",
            "\"\u{1}\"",
            "\"\\x\"",
            "\"\\ud800\"",
            "\"\\udc00\"",
            "[] []",
            "NaN",
        ] {
            assert!(read(text).is_err(), "{text}");
        }
        assert!(parse(b"\"\xff\"", &Limits::default()).is_err());
        assert!(matches!(
            parse(&[0xFF, 0xFE, b'[', 0], &Limits::default()),
            Err(Error::Invalid {
                field: "encoding",
                ..
            })
        ));
    }

    #[test]
    fn limits_are_applied() {
        let base = Limits::default();
        let cases = [
            (
                "max_input",
                Limits {
                    max_input: 3,
                    ..base
                },
            ),
            (
                "max_count",
                Limits {
                    max_count: 1,
                    ..base
                },
            ),
            (
                "max_alloc",
                Limits {
                    max_alloc: 2,
                    ..base
                },
            ),
            (
                "max_total_alloc",
                Limits {
                    max_total_alloc: 2,
                    ..base
                },
            ),
            (
                "max_depth",
                Limits {
                    max_depth: 1,
                    ..base
                },
            ),
        ];
        for (name, limits) in cases {
            let result = parse(b"[[\"abc\",1]]", &limits);
            assert!(
                matches!(result, Err(Error::Limit { limit, .. }) if limit == name),
                "{name}: {result:?}"
            );
        }
        let unbounded = Limits {
            max_depth: u32::MAX,
            ..base
        };
        assert!(matches!(
            parse(&vec![b'['; 100_000], &unbounded),
            Err(Error::Limit {
                limit: "max_depth",
                ..
            })
        ));
    }
}
