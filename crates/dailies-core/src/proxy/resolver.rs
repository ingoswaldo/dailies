//! The resolver for clean URLs on macOS 14 and 15 (EN-6, ADR-0014): a tiny DNS server on a
//! loopback UDP port, which `/etc/resolver/localhost` points the system at. It answers
//! `localhost` and every name under it with A `127.0.0.1` and a TTL of 0, any other type
//! under it with no records (NODATA, so the name still exists), and refuses every other
//! name. The proxy listens on `127.0.0.1`, so there is no AAAA `::1`: a client trying `::1`
//! first would be refused before it fell back.

use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use tokio::net::UdpSocket;
use tracing::{debug, warn};

/// The resolver, bound to its loopback port and ready to [`run`](Self::run).
#[derive(Debug)]
pub(crate) struct Resolver {
    socket: UdpSocket,
    addr: SocketAddr,
}

impl Resolver {
    /// Binds `127.0.0.1:<port>` over UDP; port 0 picks a free one. Never another address
    /// (NF-7).
    pub(crate) async fn bind(port: u16) -> io::Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, port)).await?;
        let addr = socket.local_addr()?;
        Ok(Self { socket, addr })
    }

    pub(crate) fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Answers queries until the task running it is aborted.
    pub(crate) async fn run(self) {
        // The largest DNS message over UDP without EDNS is 512 bytes; EDNS clients may send
        // more, and a query that doesn't fit is answered as malformed.
        let mut buffer = [0_u8; 1500];
        loop {
            let (length, client) = match self.socket.recv_from(&mut buffer).await {
                Ok(received) => received,
                Err(error) => {
                    warn!(%error, "the resolver could not receive a query");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            };
            let Some(response) = answer(&buffer[..length]) else {
                continue;
            };
            if let Err(error) = self.socket.send_to(&response, client).await {
                debug!(%error, "the resolver could not answer a query");
            }
        }
    }
}

/// The DNS header's length.
const HEADER: usize = 12;
const TYPE_A: u16 = 1;
const TYPE_ANY: u16 = 255;
const CLASS_IN: u16 = 1;
const NO_ERROR: u8 = 0;
const FORMAT_ERROR: u8 = 1;
const NOT_IMPLEMENTED: u8 = 4;
const REFUSED: u8 = 5;

/// The response to the DNS message `query`, or `None` when it shouldn't get one: it is too
/// short to hold a header, or is itself a response.
pub(crate) fn answer(query: &[u8]) -> Option<Vec<u8>> {
    let header = query.get(..HEADER)?;
    let flags = u16::from_be_bytes([header[2], header[3]]);
    if flags & 0x8000 != 0 {
        return None;
    }
    let opcode = (flags >> 11) & 0x0f;
    if opcode != 0 {
        return Some(response(header, &[], NOT_IMPLEMENTED, false));
    }
    let questions = u16::from_be_bytes([header[4], header[5]]);
    let Some(question) = (questions == 1).then(|| read_question(query)).flatten() else {
        return Some(response(header, &[], FORMAT_ERROR, false));
    };
    if !is_localhost(&question.name) {
        return Some(response(header, question.bytes, REFUSED, false));
    }
    let with_address = question.class == CLASS_IN && matches!(question.kind, TYPE_A | TYPE_ANY);
    Some(response(header, question.bytes, NO_ERROR, with_address))
}

/// The one question of a query.
struct Question<'a> {
    /// The name, its labels joined with dots, lowercase.
    name: String,
    kind: u16,
    class: u16,
    /// The question as it is in the query, to repeat in the response.
    bytes: &'a [u8],
}

/// The question that follows the header, if it is well formed. Names in a query never
/// point elsewhere in the message, so a pointer is malformed here.
fn read_question(query: &[u8]) -> Option<Question<'_>> {
    let mut at = HEADER;
    let mut labels = Vec::new();
    loop {
        let length = usize::from(*query.get(at)?);
        at += 1;
        if length == 0 {
            break;
        }
        if length > 63 {
            return None;
        }
        let label = query.get(at..at + length)?;
        labels.push(String::from_utf8_lossy(label).to_ascii_lowercase());
        at += length;
    }
    let fixed = query.get(at..at + 4)?;
    Some(Question {
        name: labels.join("."),
        kind: u16::from_be_bytes([fixed[0], fixed[1]]),
        class: u16::from_be_bytes([fixed[2], fixed[3]]),
        bytes: &query[HEADER..at + 4],
    })
}

/// `localhost`, or a name under it.
fn is_localhost(name: &str) -> bool {
    name == "localhost" || name.ends_with(".localhost")
}

/// A response to the query whose header is `header`, repeating `question` (none when it was
/// malformed), with `rcode`, and with A `127.0.0.1` when `with_address`.
fn response(header: &[u8], question: &[u8], rcode: u8, with_address: bool) -> Vec<u8> {
    let mut message = Vec::with_capacity(HEADER + question.len() + 16);
    // The query's id.
    message.extend_from_slice(&header[..2]);
    // QR and AA set, the query's opcode and RD kept, RA clear: this server never recurses.
    let opcode_and_rd = header[2] & 0x79;
    message.push(0x84 | opcode_and_rd);
    message.push(rcode);
    let questions = u16::from(!question.is_empty());
    let answers = u16::from(with_address);
    for count in [questions, answers, 0, 0] {
        message.extend_from_slice(&count.to_be_bytes());
    }
    message.extend_from_slice(question);
    if with_address {
        // The name, as a pointer to the question's, which starts right after the header.
        message.extend_from_slice(&[0xc0, 0x0c]);
        message.extend_from_slice(&TYPE_A.to_be_bytes());
        message.extend_from_slice(&CLASS_IN.to_be_bytes());
        // TTL 0: nobody caches the answer, so turning clean URLs off takes effect at once.
        message.extend_from_slice(&0_u32.to_be_bytes());
        message.extend_from_slice(&4_u16.to_be_bytes());
        message.extend_from_slice(&Ipv4Addr::LOCALHOST.octets());
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    const TYPE_AAAA: u16 = 28;

    /// A query for `name` of type `kind`, id 0x1234, recursion desired, as `dig` sends it.
    fn query(name: &str, kind: u16) -> Vec<u8> {
        let mut message = vec![0x12, 0x34, 0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0];
        for label in name.split('.') {
            message.push(u8::try_from(label.len()).unwrap());
            message.extend_from_slice(label.as_bytes());
        }
        message.push(0);
        message.extend_from_slice(&kind.to_be_bytes());
        message.extend_from_slice(&CLASS_IN.to_be_bytes());
        message
    }

    fn rcode(response: &[u8]) -> u8 {
        response[3] & 0x0f
    }

    fn answers(response: &[u8]) -> u16 {
        u16::from_be_bytes([response[6], response[7]])
    }

    #[test]
    fn a_name_under_localhost_gets_127_0_0_1_with_no_ttl() {
        let query = query("feature-x.Shop.localhost", TYPE_A);

        let response = answer(&query).unwrap();

        assert_eq!(&response[..2], [0x12, 0x34], "the id");
        assert_eq!(response[2] & 0x80, 0x80, "a response");
        assert_eq!(response[2] & 0x04, 0x04, "authoritative");
        assert_eq!(response[2] & 0x01, 0x01, "recursion desired, as asked");
        assert_eq!(rcode(&response), NO_ERROR);
        assert_eq!(answers(&response), 1);
        let record = &response[query.len()..];
        assert_eq!(
            record,
            [0xc0, 0x0c, 0, 1, 0, 1, 0, 0, 0, 0, 0, 4, 127, 0, 0, 1]
        );
    }

    #[test]
    fn localhost_itself_gets_127_0_0_1() {
        let response = answer(&query("localhost", TYPE_A)).unwrap();

        assert_eq!(rcode(&response), NO_ERROR);
        assert_eq!(answers(&response), 1);
    }

    #[test]
    fn aaaa_under_localhost_has_no_records_but_the_name_exists() {
        let response = answer(&query("feature-x.shop.localhost", TYPE_AAAA)).unwrap();

        assert_eq!(rcode(&response), NO_ERROR);
        assert_eq!(answers(&response), 0);
    }

    #[test]
    fn any_other_name_is_refused() {
        for name in ["example.com", "localhost.example.com", "shop.test"] {
            let response = answer(&query(name, TYPE_A)).unwrap();

            assert_eq!(rcode(&response), REFUSED, "{name}");
            assert_eq!(answers(&response), 0, "{name}");
        }
    }

    #[test]
    fn a_response_or_a_message_shorter_than_a_header_gets_nothing() {
        let mut response = query("a.localhost", TYPE_A);
        response[2] |= 0x80;

        assert_eq!(answer(&response), None);
        assert_eq!(answer(&[0x12, 0x34, 0x01]), None);
    }

    #[test]
    fn a_malformed_question_is_a_format_error() {
        let mut truncated = query("a.localhost", TYPE_A);
        truncated.truncate(truncated.len() - 3);
        let mut two_questions = query("a.localhost", TYPE_A);
        two_questions[5] = 2;

        for malformed in [truncated, two_questions] {
            let response = answer(&malformed).unwrap();
            assert_eq!(rcode(&response), FORMAT_ERROR);
            assert_eq!(&response[4..6], [0, 0], "no question repeated");
        }
    }

    #[test]
    fn another_opcode_is_not_implemented() {
        let mut status = query("a.localhost", TYPE_A);
        status[2] = 0x10;

        let response = answer(&status).unwrap();

        assert_eq!(rcode(&response), NOT_IMPLEMENTED);
    }
}
