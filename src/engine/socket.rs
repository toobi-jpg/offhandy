//! The WebSocket to a browser of the user: as much of RFC 6455 as its DevTools need.

use crate::engine::run::Stop;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::time::Duration;

/// The key and the mask only keep proxies from mixing things up, and there is none on the way. So the key is the example of the standard, whose
/// answer is known.
const KEY: &str = "dGhlIHNhbXBsZSBub25jZQ==";
const ACCEPT: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";
const MASK: [u8; 4] = [0x37, 0xfa, 0x21, 0x3d];

/// Bytes of one message. The largest ones are pages that are saved as a file.
const LONGEST: u64 = 1 << 30;

pub const TEXT: u8 = 1;
const CLOSE: u8 = 8;
const PING: u8 = 9;
const PONG: u8 = 10;

/// Connects to this PC and returns the head of the answer too. That can take until the user has pressed a button, so `wait` runs four times a
/// second until then, and its error ends it.
pub fn open(port: u16, path: &str, mut wait: impl FnMut() -> Result<(), Stop>) -> Result<io::Result<(TcpStream, String)>, Stop> {
    let ask = || {
        let mut stream = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), Duration::from_secs(5))?;
        stream.set_nodelay(true)?;
        stream.set_write_timeout(Some(Duration::from_secs(10)))?;
        stream.set_read_timeout(Some(Duration::from_millis(250)))?;
        // without an Origin: Chrome refuses those of websites
        let head = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {KEY}\r\nSec-WebSocket-Version: 13\r\n\r\n");
        stream.write_all(head.as_bytes())?;
        Ok(stream)
    };
    let mut stream = match ask() {
        Ok(stream) => stream,
        Err(e) => return Ok(Err(e)),
    };
    let (mut head, mut byte) = (Vec::new(), [0]);
    // byte by byte: what comes after the head is a message already
    while !head.ends_with(b"\r\n\r\n") && head.len() < 8192 {
        match stream.read(&mut byte) {
            Ok(0) => return Ok(Err(ErrorKind::UnexpectedEof.into())),
            Ok(_) => head.push(byte[0]),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => wait()?,
            Err(e) => return Ok(Err(e)),
        }
    }
    Ok(stream.set_read_timeout(None).map(|()| (stream, String::from_utf8_lossy(&head).into_owned())))
}

pub fn is_refused(head: &str) -> bool {
    head.starts_with("HTTP/1.1 403")
}

pub fn is_open(head: &str) -> bool {
    head.starts_with("HTTP/1.1 101") && head.lines().any(|line| line.ends_with(ACCEPT))
}

/// A whole message in one frame, as a client sends it.
pub fn frame(kind: u8, text: &[u8]) -> Vec<u8> {
    let mut out = vec![0x80 | kind];
    match text.len() {
        n @ 0..126 => out.push(0x80 | n as u8),
        n @ 126..0x1_0000 => {
            out.push(0x80 | 126);
            out.extend((n as u16).to_be_bytes());
        }
        n => {
            out.push(0x80 | 127);
            out.extend((n as u64).to_be_bytes());
        }
    }
    out.extend(MASK);
    out.extend(text.iter().zip(MASK.iter().cycle()).map(|(byte, mask)| byte ^ mask));
    out
}

fn bytes<const N: usize>(from: &mut impl Read) -> Option<[u8; N]> {
    let mut out = [0; N];
    from.read_exact(&mut out).ok()?;
    Some(out)
}

/// The next message, from all its frames. None: the connection has ended. `answer` sends the frame that a ping or the end asks for.
pub fn message(from: &mut impl Read, mut answer: impl FnMut(Vec<u8>)) -> Option<Vec<u8>> {
    let mut whole = Vec::new();
    loop {
        let [first, second] = bytes(from)?;
        let long = match second {
            126 => u16::from_be_bytes(bytes(from)?).into(),
            127 => u64::from_be_bytes(bytes(from)?),
            n => n.into(),
        };
        // nobody has asked for an extension, and only a client has a mask
        if first & 0x70 != 0 || second > 127 || long > LONGEST - whole.len() as u64 {
            return None;
        }
        let mut text = Vec::new();
        from.by_ref().take(long).read_to_end(&mut text).ok().filter(|n| *n as u64 == long)?;
        match first & 0x0F {
            CLOSE => {
                answer(frame(CLOSE, &text));
                return None;
            }
            PING => answer(frame(PONG, &text)),
            PONG => {}
            _ => {
                whole.append(&mut text);
                if first & 0x80 != 0 {
                    return Some(whole);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    /// A frame as a server sends it, without a mask.
    fn from_server(first: u8, text: &[u8]) -> Vec<u8> {
        let mut out = frame(0, text);
        out.truncate(out.len() - text.len() - MASK.len());
        (out[0], out[1]) = (first, out[1] & 0x7F);
        out.extend(text);
        out
    }

    #[test]
    fn a_frame_has_its_length_and_its_mask() {
        assert_eq!(frame(TEXT, b"Hello"), [0x81, 0x85, 0x37, 0xfa, 0x21, 0x3d, 0x7f, 0x9f, 0x4d, 0x51, 0x58]); // the example of RFC 6455
        for (long, head) in [
            (125, vec![0x81, 0xFD]),
            (126, vec![0x81, 0xFE, 0, 126]),
            (65535, vec![0x81, 0xFE, 0xFF, 0xFF]),
            (65536, vec![0x81, 0xFF, 0, 0, 0, 0, 0, 1, 0, 0]),
        ] {
            let frame = frame(TEXT, &vec![b'a'; long]);
            assert!(frame.starts_with(&head) && frame.len() == head.len() + MASK.len() + long, "{long}");
        }
    }

    #[test]
    fn a_message_comes_whole_also_in_pieces() {
        let long = vec![b'x'; 70_000];
        let sent = [
            from_server(0x01, b"{\"id\""),
            from_server(0x89, b"still there?"), // between two pieces
            from_server(0x80, b":1}"),
            from_server(0x81, &long),
            from_server(0x81, &long[..300]),
            from_server(0x88, b""),
            from_server(0x81, b"too late"),
        ]
        .concat();
        let (mut from, mut answers) = (&sent[..], Vec::new());
        let mut next = || message(&mut from, |frame| answers.push(frame));
        assert_eq!([next(), next(), next(), next()], [Some(b"{\"id\":1}".to_vec()), Some(long.clone()), Some(long[..300].to_vec()), None]);
        assert_eq!(answers, [frame(PONG, b"still there?"), frame(CLOSE, b"")]);
    }

    #[test]
    fn a_broken_message_ends_the_connection() {
        let (whole, compressed) = (from_server(0x81, b"Hello"), from_server(0xC1, b"Hello"));
        for wrong in [&whole[..4], &compressed, &frame(TEXT, b"Hello"), &[0x81, 127, 0xFF, 0, 0, 0, 0, 0, 0, 0]] {
            assert_eq!(message(&mut &wrong[..], |_| {}), None, "{wrong:?}");
        }
    }

    #[test]
    fn the_answer_can_wait_for_the_user() {
        let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = door.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut stream, _) = door.accept().unwrap();
            let mut asked = Vec::new();
            while !asked.ends_with(b"\r\n\r\n") {
                asked.extend(bytes::<1>(&mut stream).unwrap());
            }
            thread::sleep(Duration::from_millis(600)); // the user looks for the button
            let head = format!("HTTP/1.1 101 Switching Protocols\r\nSec-WebSocket-Accept: {ACCEPT}\r\n\r\n");
            stream.write_all(&[head.as_bytes(), &from_server(0x81, b"first")].concat()).unwrap();
            String::from_utf8(asked).unwrap()
        });
        let mut waits = 0;
        let answer = open(port, "/devtools/browser", || {
            waits += 1;
            Ok(())
        });
        let Ok(Ok((mut stream, head))) = answer else { panic!("no answer") };
        assert!(is_open(&head) && waits > 0, "{waits}: {head}");
        assert_eq!(message(&mut stream, |_| {}), Some(b"first".to_vec()));
        let asked = server.join().unwrap();
        assert!(asked.starts_with("GET /devtools/browser HTTP/1.1\r\n") && !asked.contains("Origin"), "{asked}");
    }

    #[test]
    fn a_wait_can_end_without_an_answer() {
        let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap(); // it takes the connection and says nothing
        let answer = open(door.local_addr().unwrap().port(), "/", || Err(Stop::Fail("over".into())));
        assert!(answer.is_err_and(|stop| stop.text() == "over"));
    }

    #[test]
    fn only_the_right_answer_opens_it() {
        let open = format!("HTTP/1.1 101 WebSocket Protocol Handshake\r\nUpgrade: WebSocket\r\nSec-WebSocket-Accept: {ACCEPT}\r\n\r\n");
        assert!(is_open(&open) && !is_refused(&open));
        assert!(!is_open("HTTP/1.1 101 Switching Protocols\r\n\r\n") && !is_open("HTTP/1.1 404 Not Found\r\n\r\n"));
        assert!(is_refused("HTTP/1.1 403 Forbidden\r\nContent-Length:19\r\n\r\n"));
    }
}
