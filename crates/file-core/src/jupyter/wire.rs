//! How a kernel is spoken to: Jupyter's messages, signed, over ZeroMQ's own
//! protocol (ZMTP 3.0, https://rfc.zeromq.org/spec/23/) on the machine's own
//! loopback. A kernel listens and the app calls, so only a caller's half of
//! the protocol is here: a greeting, a handshake without a password, and
//! frames.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{json, Value};
use sha2::{Digest as _, Sha256};

/// The largest frame taken: a picture may be large, and a length that is no length is not asked for.
const MOST: u64 = 512 << 20;

fn broken(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

/// One frame: whether another follows, whether it is a command of the protocol's own, and what is in it.
fn read_frame(from: &mut impl Read) -> io::Result<(bool, bool, Vec<u8>)> {
    let mut head = [0u8; 1];
    from.read_exact(&mut head)?;
    let flags = head[0];
    if flags & !0x07 != 0 {
        return Err(broken("no frame"));
    }
    let long = if flags & 0x02 != 0 {
        let mut long = [0u8; 8];
        from.read_exact(&mut long)?;
        u64::from_be_bytes(long)
    } else {
        let mut long = [0u8; 1];
        from.read_exact(&mut long)?;
        long[0] as u64
    };
    if long > MOST {
        return Err(broken("a frame too large"));
    }
    // Grown as it comes: a length alone is no reason to take the memory.
    let mut body = Vec::new();
    from.take(long).read_to_end(&mut body)?;
    if body.len() as u64 != long {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok((flags & 0x01 != 0, flags & 0x04 != 0, body))
}

fn frame(more: bool, command: bool, body: &[u8], out: &mut Vec<u8>) {
    let flags = u8::from(more) | u8::from(command) << 2;
    match u8::try_from(body.len()) {
        Ok(long) => out.extend([flags, long]),
        Err(_) => {
            out.push(flags | 0x02);
            out.extend((body.len() as u64).to_be_bytes());
        }
    }
    out.extend_from_slice(body);
}

/// Calls a socket of the kernel's as a socket of this kind (`DEALER`, `SUB`), under a name of the caller's.
pub fn call(port: u16, kind: &str, name: &str) -> io::Result<TcpStream> {
    let mut s = TcpStream::connect(("127.0.0.1", port))?;
    s.set_nodelay(true)?;
    // A kernel that listens and says nothing is not waited for.
    s.set_read_timeout(Some(std::time::Duration::from_secs(10)))?;
    let mut greeting = [0u8; 64];
    greeting[0] = 0xff;
    greeting[9] = 0x7f;
    greeting[10] = 3;
    greeting[12..16].copy_from_slice(b"NULL");
    s.write_all(&greeting)?;
    let mut theirs = [0u8; 64];
    s.read_exact(&mut theirs)?;
    if theirs[0] != 0xff || theirs[9] & 1 == 0 || theirs[10] < 3 || !theirs[12..].starts_with(b"NULL\0") {
        return Err(broken("no ZeroMQ 3"));
    }
    let mut ready = b"\x05READY".to_vec();
    for (key, value) in [("Socket-Type", kind), ("Identity", name)] {
        ready.push(key.len() as u8);
        ready.extend(key.as_bytes());
        ready.extend((value.len() as u32).to_be_bytes());
        ready.extend(value.as_bytes());
    }
    let mut out = Vec::new();
    frame(false, true, &ready, &mut out);
    if kind == "SUB" {
        // All it has to say.
        frame(false, false, &[1], &mut out);
    }
    s.write_all(&out)?;
    let (_, command, body) = read_frame(&mut s)?;
    if !command || !body.starts_with(b"\x05READY") {
        return Err(broken("the kernel did not answer"));
    }
    s.set_read_timeout(None)?;
    Ok(s)
}

/// The parts of the next message.
fn read_parts(from: &mut impl Read) -> io::Result<Vec<Vec<u8>>> {
    let mut parts = Vec::new();
    loop {
        let (more, command, body) = read_frame(from)?;
        if command {
            continue;
        }
        parts.push(body);
        if !more {
            return Ok(parts);
        }
    }
}

/// HMAC with SHA-256 (RFC 2104), in letters.
fn signed(key: &str, parts: &[&[u8]]) -> String {
    let mut block = [0u8; 64];
    match key.len() {
        0..=64 => block[..key.len()].copy_from_slice(key.as_bytes()),
        _ => block[..32].copy_from_slice(&Sha256::digest(key)),
    }
    let mut inner = Sha256::new();
    inner.update(block.map(|b| b ^ 0x36));
    parts.iter().for_each(|p| inner.update(p));
    let mut outer = Sha256::new();
    outer.update(block.map(|b| b ^ 0x5c));
    outer.update(inner.finalize());
    outer.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

const MARK: &[u8] = b"<IDS|MSG>";

/// A message of the kernel's.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub kind: String,
    /// The id of the request it answers.
    pub of: String,
    pub content: Value,
    /// Its own head, which an answer to it names.
    pub head: Value,
}

/// Who speaks, and what the kernel knows it by.
#[derive(Clone, Debug)]
pub struct Session {
    pub name: String,
    pub key: String,
}

impl Session {
    pub fn new() -> Self {
        Session { name: some(), key: some() }
    }

    /// Sends a request, and says its id.
    pub fn send(&self, to: &mut impl Write, kind: &str, content: &Value) -> io::Result<String> {
        self.answer(to, kind, content, &json!({}))
    }

    /// Sends what answers a message of the kernel's, by that one's head.
    pub fn answer(&self, to: &mut impl Write, kind: &str, content: &Value, head: &Value) -> io::Result<String> {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let id = format!("{}_{}", self.name, COUNT.fetch_add(1, Ordering::Relaxed));
        let date = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, true);
        let header = json!({"msg_id": id, "session": self.name, "username": "", "date": date, "msg_type": kind, "version": "5.3"}).to_string();
        let (content, parent) = (content.to_string(), head.to_string());
        let parts: [&[u8]; 4] = [header.as_bytes(), parent.as_bytes(), b"{}", content.as_bytes()];
        let mut out = Vec::new();
        frame(true, false, MARK, &mut out);
        frame(true, false, signed(&self.key, &parts).as_bytes(), &mut out);
        for (i, part) in parts.iter().enumerate() {
            frame(i < 3, false, part, &mut out);
        }
        to.write_all(&out)?;
        Ok(id)
    }

    /// The next message. One that is not signed as the kernel signs is passed over.
    pub fn read(&self, from: &mut impl Read) -> io::Result<Message> {
        loop {
            let parts = read_parts(from)?;
            let Some(at) = parts.iter().position(|p| p == MARK) else { continue };
            let [sign, header, parent, more, content, ..] = &parts[at + 1..] else { continue };
            if signed(&self.key, &[header, parent, more, content]).as_bytes() != sign.as_slice() {
                continue;
            }
            let read = |part: &[u8]| serde_json::from_slice::<Value>(part).unwrap_or_default();
            let word = |v: &Value, name: &str| v.get(name).and_then(Value::as_str).unwrap_or_default().to_string();
            let head = read(header);
            return Ok(Message { kind: word(&head, "msg_type"), of: word(&read(parent), "msg_id"), content: read(content), head });
        }
    }
}

/// Letters no one else can guess.
fn some() -> String {
    let mut bytes = [0u8; 16];
    let read = std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut bytes));
    if read.is_err() {
        // The seeds of the maps, which the system gives at random.
        for half in bytes.chunks_mut(8) {
            use std::hash::{BuildHasher as _, Hasher as _};
            half.copy_from_slice(&std::hash::RandomState::new().build_hasher().finish().to_be_bytes());
        }
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_signed_and_read_back() {
        // RFC 4231, the second case.
        assert_eq!(signed("Jefe", &[b"what do ya want ", b"for nothing?"]), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
        let s = Session::new();
        let mut wire = Vec::new();
        let long = "x".repeat(70_000);
        let id = s.send(&mut wire, "execute_request", &json!({"code": long})).unwrap();
        let got = s.read(&mut wire.as_slice()).unwrap();
        assert_eq!((got.kind.as_str(), got.of.as_str(), got.content["code"].as_str()), ("execute_request", "", Some(long.as_str())));
        assert!(id.starts_with(&s.name));
        // By another's key it is no message, and after it there is nothing.
        assert!(Session::new().read(&mut wire.as_slice()).is_err());
    }

    #[test]
    fn what_is_no_frame_is_refused() {
        for bytes in [&[0xffu8, 1, 2][..], &[0x02, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff], &[0x00, 9, 1], &[]] {
            assert!(read_frame(&mut &bytes[..]).is_err());
        }
        let mut out = Vec::new();
        frame(true, false, &[7; 300], &mut out);
        assert_eq!(read_frame(&mut out.as_slice()).unwrap(), (true, false, vec![7; 300]));
    }
}
