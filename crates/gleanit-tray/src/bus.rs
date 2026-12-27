//! 会话总线的最小客户端：只有托盘用得到的那一部分 D-Bus 线格式（小端）。

use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::os::linux::net::SocketAddrExt as _;
use std::os::unix::fs::MetadataExt as _;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// 总线规定的单条消息上限是 128 MiB；托盘收到的都很小，超过这个数就断开。
const LARGEST: usize = 1 << 20;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Byte(u8),
    Bool(bool),
    I32(i32),
    U32(u32),
    Str(String),
    Path(String),
    Bytes(Vec<u8>),
    /// 元素的签名与元素；字典是 `{..}` 元素的数组。
    Array(String, Vec<Value>),
    Struct(Vec<Value>),
    Variant(Box<Value>),
    /// 托盘不看的数值类型，只为读过去。
    Skipped,
}

impl Value {
    pub fn str(text: impl Into<String>) -> Self {
        Self::Str(text.into())
    }

    /// `a{sv}`。
    pub fn dict(entries: Vec<(&str, Value)>) -> Self {
        Self::Array(
            String::from("{sv}"),
            entries
                .into_iter()
                .map(|(key, value)| Self::Struct(vec![Self::str(key), value.boxed()]))
                .collect(),
        )
    }

    pub fn boxed(self) -> Self {
        Self::Variant(Box::new(self))
    }

    fn signature(&self) -> String {
        match self {
            Self::Byte(_) | Self::Skipped => String::from("y"),
            Self::Bool(_) => String::from("b"),
            Self::I32(_) => String::from("i"),
            Self::U32(_) => String::from("u"),
            Self::Str(_) => String::from("s"),
            Self::Path(_) => String::from("o"),
            Self::Bytes(_) => String::from("ay"),
            Self::Array(element, _) => format!("a{element}"),
            Self::Struct(fields) => {
                let inner: String = fields.iter().map(Self::signature).collect();
                format!("({inner})")
            }
            Self::Variant(_) => String::from("v"),
        }
    }

    fn write(&self, out: &mut Vec<u8>) {
        match self {
            Self::Byte(byte) => out.push(*byte),
            Self::Skipped => out.push(0),
            Self::Bool(on) => put_u32(out, u32::from(*on)),
            Self::I32(number) => put_u32(out, number.cast_unsigned()),
            Self::U32(number) => put_u32(out, *number),
            Self::Str(text) | Self::Path(text) => {
                put_u32(out, length(text.len()));
                out.extend_from_slice(text.as_bytes());
                out.push(0);
            }
            Self::Bytes(bytes) => {
                put_u32(out, length(bytes.len()));
                out.extend_from_slice(bytes);
            }
            Self::Array(element, items) => {
                put_u32(out, 0);
                let size_at = out.len() - 4;
                pad(out, alignment(element.as_bytes().first().copied()));
                let start = out.len();
                for item in items {
                    item.write(out);
                }
                let size = length(out.len() - start);
                out[size_at..size_at + 4].copy_from_slice(&size.to_le_bytes());
            }
            Self::Struct(fields) => {
                pad(out, 8);
                for field in fields {
                    field.write(out);
                }
            }
            Self::Variant(inner) => {
                put_signature(out, &inner.signature());
                inner.write(out);
            }
        }
    }
}

fn length(size: usize) -> u32 {
    u32::try_from(size).unwrap_or(u32::MAX)
}

fn pad(out: &mut Vec<u8>, to: usize) {
    out.resize(out.len().next_multiple_of(to), 0);
}

fn put_u32(out: &mut Vec<u8>, number: u32) {
    pad(out, 4);
    out.extend_from_slice(&number.to_le_bytes());
}

fn put_signature(out: &mut Vec<u8>, signature: &str) {
    out.push(u8::try_from(signature.len()).unwrap_or(u8::MAX));
    out.extend_from_slice(signature.as_bytes());
    out.push(0);
}

const fn alignment(kind: Option<u8>) -> usize {
    match kind {
        Some(b'x' | b't' | b'd' | b'(' | b'{') => 8,
        Some(b'n' | b'q') => 2,
        Some(b'y' | b'g' | b'v') => 1,
        _ => 4,
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn align(&mut self, to: usize) {
        self.at = self.at.next_multiple_of(to);
    }

    fn take(&mut self, size: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(size)?;
        let taken = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(taken)
    }

    fn u32(&mut self) -> Option<u32> {
        self.align(4);
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn text(&mut self, size: usize) -> Option<String> {
        let text = String::from_utf8(self.take(size)?.to_vec()).ok()?;
        self.take(1)?;
        Some(text)
    }

    /// 读一个完整类型；`signature` 前进到它之后。`depth` 挡住嵌套过深的消息。
    fn value(&mut self, signature: &mut &[u8], depth: u8) -> Option<Value> {
        let (&kind, rest) = signature.split_first()?;
        *signature = rest;
        let depth = depth.checked_sub(1)?;
        Some(match kind {
            b'y' => Value::Byte(self.take(1)?[0]),
            b'b' => Value::Bool(self.u32()? != 0),
            b'i' => Value::I32(self.u32()?.cast_signed()),
            b'u' | b'h' => Value::U32(self.u32()?),
            b'n' | b'q' => {
                self.align(2);
                self.take(2)?;
                Value::Skipped
            }
            b'x' | b't' | b'd' => {
                self.align(8);
                self.take(8)?;
                Value::Skipped
            }
            b's' | b'o' => {
                let size = self.u32()? as usize;
                let text = self.text(size)?;
                if kind == b's' {
                    Value::Str(text)
                } else {
                    Value::Path(text)
                }
            }
            b'g' => {
                let size = usize::from(self.take(1)?[0]);
                Value::Str(self.text(size)?)
            }
            b'v' => {
                let size = usize::from(self.take(1)?[0]);
                let inner = self.text(size)?;
                Value::Variant(Box::new(self.value(&mut inner.as_bytes(), depth)?))
            }
            b'(' | b'{' => {
                self.align(8);
                let mut fields = Vec::new();
                while !matches!(signature.first()?, b')' | b'}') {
                    fields.push(self.value(signature, depth)?);
                }
                *signature = &signature[1..];
                Value::Struct(fields)
            }
            b'a' => {
                let size = self.u32()? as usize;
                let element = *signature;
                *signature = &signature[one_type(signature)?..];
                self.align(alignment(element.first().copied()));
                let end = self.at.checked_add(size)?;
                let mut items = Vec::new();
                while self.at < end {
                    let before = self.at;
                    items.push(self.value(&mut { element }, depth)?);
                    if self.at == before {
                        return None;
                    }
                }
                let element = &element[..element.len() - signature.len()];
                Value::Array(String::from_utf8(element.to_vec()).ok()?, items)
            }
            _ => return None,
        })
    }
}

/// 签名开头那一个完整类型有多长。
fn one_type(signature: &[u8]) -> Option<usize> {
    let mut depth = 0_usize;
    for (at, kind) in signature.iter().enumerate() {
        match kind {
            b'a' => continue,
            b'(' | b'{' => depth += 1,
            b')' | b'}' => depth = depth.checked_sub(1)?,
            _ => {}
        }
        if depth == 0 {
            return Some(at + 1);
        }
    }
    None
}

pub const CALL: u8 = 1;
const REPLY: u8 = 2;
const ERROR: u8 = 3;
pub const SIGNAL: u8 = 4;

#[derive(Debug, Default, PartialEq)]
pub struct Message {
    pub kind: u8,
    pub serial: u32,
    pub no_reply: bool,
    pub path: String,
    pub interface: String,
    pub member: String,
    pub sender: String,
    pub body: Vec<Value>,
}

/// 头字段的编号：1 路径、2 接口、3 成员、4 错误名、5 回复的序号、6 收件人、7 发件人、8 正文签名。
fn encode(kind: u8, serial: u32, fields: &[(u8, Value)], body: &[Value]) -> Vec<u8> {
    let mut content = Vec::new();
    for value in body {
        value.write(&mut content);
    }
    let mut out = vec![b'l', kind, 0, 1];
    put_u32(&mut out, length(content.len()));
    put_u32(&mut out, serial);
    let start = out.len();
    put_u32(&mut out, 0);
    let fields_at = out.len();
    for (code, value) in fields {
        pad(&mut out, 8);
        out.push(*code);
        value.clone().boxed().write(&mut out);
    }
    if !body.is_empty() {
        pad(&mut out, 8);
        out.push(8);
        put_signature(&mut out, "g");
        let signature: String = body.iter().map(Value::signature).collect();
        put_signature(&mut out, &signature);
    }
    let size = length(out.len() - fields_at);
    out[start..start + 4].copy_from_slice(&size.to_le_bytes());
    pad(&mut out, 8);
    out.extend_from_slice(&content);
    out
}

/// `head` 是到头字段长度为止的 16 字节，`rest` 是其后的全部。
fn decode(head: &[u8; 16], rest: &[u8], fields_size: usize) -> Option<Message> {
    let whole = [head.as_slice(), rest].concat();
    let mut reader = Reader {
        bytes: &whole,
        at: 12,
    };
    let Value::Array(_, fields) = reader.value(&mut b"a(yv)".as_slice(), 32)? else {
        return None;
    };
    let mut message = Message {
        kind: head[1],
        no_reply: head[2] & 1 != 0,
        serial: u32::from_le_bytes([head[8], head[9], head[10], head[11]]),
        ..Message::default()
    };
    let mut signature = String::new();
    for field in fields {
        let Value::Struct(field) = field else {
            return None;
        };
        let [Value::Byte(code), Value::Variant(value)] = field.as_slice() else {
            return None;
        };
        if let Value::Str(text) | Value::Path(text) = value.as_ref() {
            let slot = match code {
                1 => &mut message.path,
                2 => &mut message.interface,
                3 => &mut message.member,
                7 => &mut message.sender,
                8 => &mut signature,
                _ => continue,
            };
            slot.clone_from(text);
        }
    }
    // 正文自己从 0 开始对齐。
    let start = (16 + fields_size).next_multiple_of(8);
    let mut reader = Reader {
        bytes: whole.get(start..)?,
        at: 0,
    };
    let mut signature = signature.as_bytes();
    while !signature.is_empty() {
        message.body.push(reader.value(&mut signature, 32)?);
    }
    Some(message)
}

#[derive(Clone)]
pub struct Bus {
    out: Arc<Mutex<UnixStream>>,
    serial: Arc<AtomicU32>,
}

pub struct Incoming(BufReader<UnixStream>);

impl Incoming {
    pub fn next(&mut self) -> io::Result<Message> {
        let mut head = [0; 16];
        self.0.read_exact(&mut head)?;
        let number = |at: usize| {
            u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]) as usize
        };
        let (body, fields) = (number(4), number(12));
        if head[0] != b'l' || body > LARGEST || fields > LARGEST {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut rest = vec![0; fields.next_multiple_of(8) + body];
        self.0.read_exact(&mut rest)?;
        decode(&head, &rest, fields).ok_or_else(|| io::ErrorKind::InvalidData.into())
    }
}

impl Bus {
    /// 连上会话总线并报到。
    pub fn session() -> io::Result<(Self, Incoming)> {
        let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").or_else(|_| {
            std::env::var("XDG_RUNTIME_DIR").map(|dir| format!("unix:path={dir}/bus"))
        });
        let address = address.map_err(io::Error::other)?;
        let mut stream = address
            .split(';')
            .find_map(connect)
            .ok_or_else(|| io::Error::other("连不上会话总线"))?;
        let uid: String = std::fs::metadata("/proc/self")?
            .uid()
            .to_string()
            .bytes()
            .map(|digit| format!("{digit:02x}"))
            .collect();
        stream.write_all(format!("\0AUTH EXTERNAL {uid}\r\n").as_bytes())?;
        let mut incoming = BufReader::new(stream.try_clone()?);
        let mut line = String::new();
        incoming.read_line(&mut line)?;
        if !line.starts_with("OK ") {
            return Err(io::Error::other("会话总线不认这个用户"));
        }
        stream.write_all(b"BEGIN\r\n")?;
        let bus = Self {
            out: Arc::new(Mutex::new(stream)),
            serial: Arc::new(AtomicU32::new(1)),
        };
        bus.daemon("Hello", &[])?;
        Ok((bus, Incoming(incoming)))
    }

    fn send(&self, kind: u8, fields: &[(u8, Value)], body: &[Value]) -> io::Result<()> {
        let serial = self.serial.fetch_add(1, Ordering::Relaxed);
        let bytes = encode(kind, serial, fields, body);
        self.out
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .write_all(&bytes)
    }

    pub fn call(
        &self,
        name: &str,
        path: &str,
        interface: &str,
        member: &str,
        body: &[Value],
    ) -> io::Result<()> {
        let fields = [
            (1, Value::Path(path.to_owned())),
            (2, Value::str(interface)),
            (3, Value::str(member)),
            (6, Value::str(name)),
        ];
        self.send(CALL, &fields, body)
    }

    /// 向总线自己发的请求。
    pub fn daemon(&self, member: &str, body: &[Value]) -> io::Result<()> {
        const NAME: &str = "org.freedesktop.DBus";
        self.call(NAME, "/org/freedesktop/DBus", NAME, member, body)
    }

    pub fn signal(
        &self,
        path: &str,
        interface: &str,
        member: &str,
        body: &[Value],
    ) -> io::Result<()> {
        let fields = [
            (1, Value::Path(path.to_owned())),
            (2, Value::str(interface)),
            (3, Value::str(member)),
        ];
        self.send(SIGNAL, &fields, body)
    }

    /// 回复一次调用；`None` 表示没有这个方法或属性。
    pub fn answer(&self, call: &Message, body: Option<Vec<Value>>) -> io::Result<()> {
        if call.no_reply {
            return Ok(());
        }
        let mut fields = vec![
            (5, Value::U32(call.serial)),
            (6, Value::str(call.sender.as_str())),
        ];
        match body {
            Some(body) => self.send(REPLY, &fields, &body),
            None => {
                fields.push((4, Value::str("org.freedesktop.DBus.Error.UnknownMethod")));
                self.send(ERROR, &fields, &[])
            }
        }
    }
}

fn connect(address: &str) -> Option<UnixStream> {
    let options = address.strip_prefix("unix:")?;
    options.split(',').find_map(|option| {
        let (key, value) = option.split_once('=')?;
        let value = unescape(value);
        match key {
            "path" => UnixStream::connect(std::str::from_utf8(&value).ok()?).ok(),
            "abstract" => {
                UnixStream::connect_addr(&SocketAddr::from_abstract_name(value).ok()?).ok()
            }
            _ => None,
        }
    })
}

/// 地址里不常见的字节写成 `%xx`。
fn unescape(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut parts = text.split('%');
    out.extend_from_slice(parts.next().unwrap_or_default().as_bytes());
    for part in parts {
        let byte = part
            .get(..2)
            .and_then(|code| u8::from_str_radix(code, 16).ok());
        match byte {
            Some(byte) => {
                out.push(byte);
                out.extend_from_slice(&part.as_bytes()[2..]);
            }
            None => {
                out.push(b'%');
                out.extend_from_slice(part.as_bytes());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_back(bytes: &[u8]) -> Option<Message> {
        let head: [u8; 16] = bytes.get(..16)?.try_into().ok()?;
        let fields = u32::from_le_bytes(head[12..].try_into().ok()?) as usize;
        decode(&head, &bytes[16..], fields)
    }

    #[test]
    fn a_message_reads_back_as_written() {
        let body = vec![
            Value::U32(7),
            Value::Struct(vec![
                Value::I32(-1),
                Value::dict(vec![
                    ("label", Value::str("打开")),
                    ("enabled", Value::Bool(false)),
                ]),
                Value::Array(String::from("v"), vec![Value::Byte(3).boxed()]),
            ]),
            Value::Array(String::from("(ii)"), Vec::new()),
        ];
        let fields = [
            (1, Value::Path(String::from("/MenuBar"))),
            (3, Value::str("GetLayout")),
        ];
        let bytes = encode(CALL, 9, &fields, &body);
        let message = read_back(&bytes);
        assert_eq!(
            message,
            Some(Message {
                kind: CALL,
                serial: 9,
                path: String::from("/MenuBar"),
                member: String::from("GetLayout"),
                body,
                ..Message::default()
            })
        );
        for cut in 16..bytes.len() {
            assert_eq!(read_back(&bytes[..cut]), None, "{cut}");
        }
    }

    #[test]
    fn addresses_are_unescaped() {
        assert_eq!(unescape("/run/a%20b%2Fc"), b"/run/a b/c");
    }
}
