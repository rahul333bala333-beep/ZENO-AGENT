//! Email connector (SOP EC01–EC04): read-only IMAP over TLS with an app
//! password the user saves in Windows Credential Manager.
//!
//! * The mailbox is opened with EXAMINE (read-only) and bodies are fetched
//!   with BODY.PEEK, so nothing is marked read, moved, flagged or deleted.
//! * Only headers and the first part of the text are fetched (size-capped).
//! * ZENO never sends: replies are drafts handed to the user's mail app.
//! * Plain (non-TLS) connections are refused except to this PC (tests).

use serde::Serialize;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

const PREVIEW_BYTES: usize = 1500;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Mail {
    pub uid: u32,
    pub from: String,
    pub subject: String,
    pub date: String,
    pub preview: String,
    pub unread: bool,
}

#[derive(Debug, Clone)]
pub struct Account {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
}

trait Stream: Read + Write + Send {}
impl<T: Read + Write + Send> Stream for T {}

struct Conn {
    r: BufReader<Box<dyn Stream>>,
    tag: u32,
}

// ring: the same TLS backend the HTTP client uses (no native toolchain needed).
#[allow(deprecated)]
fn tls(host: &str, tcp: TcpStream) -> Result<Box<dyn Stream>, String> {
    let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|_| "bad server name".to_string())?;
    let c = rustls::ClientConnection::new(Arc::new(cfg), name).map_err(|e| e.to_string())?;
    Ok(Box::new(rustls::StreamOwned::new(c, tcp)))
}

/// Quote a string for IMAP (no CR/LF allowed).
fn q(s: &str) -> Result<String, String> {
    if s.contains(['\r', '\n']) {
        return Err("line breaks aren't allowed".into());
    }
    Ok(format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")))
}

impl Conn {
    fn open(a: &Account) -> Result<Conn, String> {
        let local = matches!(a.host.as_str(), "127.0.0.1" | "localhost" | "::1");
        let tcp = TcpStream::connect((a.host.as_str(), a.port)).map_err(|e| format!("can't reach {} ({e})", a.host))?;
        tcp.set_read_timeout(Some(Duration::from_secs(20))).ok();
        tcp.set_write_timeout(Some(Duration::from_secs(20))).ok();
        let s: Box<dyn Stream> = if local && a.port != 993 { Box::new(tcp) } else { tls(&a.host, tcp)? };
        let mut c = Conn { r: BufReader::new(s), tag: 0 };
        let greet = c.line()?;
        if !greet.starts_with("* OK") && !greet.starts_with("* PREAUTH") {
            return Err(format!("unexpected greeting: {}", greet.chars().take(80).collect::<String>()));
        }
        c.cmd(&format!("LOGIN {} {}", q(&a.user)?, q(&a.password)?)).map_err(|e| if e.contains("NO") || e.contains("BAD") { "the mail server refused the login (check the app password)".to_string() } else { e })?;
        Ok(c)
    }

    fn line(&mut self) -> Result<String, String> {
        let mut l = String::new();
        let n = self.r.read_line(&mut l).map_err(|e| format!("mail server: {e}"))?;
        if n == 0 {
            return Err("the mail server closed the connection".into());
        }
        Ok(l)
    }

    /// Send a tagged command; return the untagged response text with any
    /// {n} literals inlined.
    fn cmd(&mut self, c: &str) -> Result<String, String> {
        self.tag += 1;
        let tag = format!("z{}", self.tag);
        let w = self.r.get_mut();
        w.write_all(format!("{tag} {c}\r\n").as_bytes()).map_err(|e| e.to_string())?;
        w.flush().map_err(|e| e.to_string())?;
        let mut out = String::new();
        loop {
            let l = self.line()?;
            if let Some(rest) = l.strip_prefix(&format!("{tag} ")) {
                if rest.starts_with("OK") {
                    return Ok(out);
                }
                return Err(rest.trim().to_string());
            }
            // A literal: {n}\r\n then n bytes.
            if let Some(n) = l.trim_end().strip_suffix('}').and_then(|x| x.rsplit_once('{')).and_then(|(_, n)| n.parse::<usize>().ok()) {
                out.push_str(&l);
                let mut buf = vec![0u8; n.min(1_000_000)];
                self.r.read_exact(&mut buf).map_err(|e| e.to_string())?;
                if n > buf.len() {
                    let mut sink = vec![0u8; n - buf.len()];
                    self.r.read_exact(&mut sink).map_err(|e| e.to_string())?;
                }
                out.push_str(&String::from_utf8_lossy(&buf));
                out.push('\n');
                continue;
            }
            out.push_str(&l);
        }
    }
}

fn header(block: &str, name: &str) -> String {
    let mut val = String::new();
    let mut on = false;
    for l in block.lines() {
        if on && (l.starts_with(' ') || l.starts_with('\t')) {
            val.push(' ');
            val.push_str(l.trim());
            continue;
        }
        on = false;
        if let Some(v) = l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim()) {
            val = v.to_string();
            on = true;
        }
    }
    decode_words(&val)
}

/// RFC 2047 encoded words (=?utf-8?B?…?= / =?utf-8?Q?…?=), UTF-8 and Latin-1.
pub fn decode_words(s: &str) -> String {
    use base64::Engine;
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("=?") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        let parts: Vec<&str> = after.splitn(4, '?').collect();
        if parts.len() == 4 && parts[3].starts_with('=') {
            let (charset, enc, text) = (parts[0].to_lowercase(), parts[1].to_uppercase(), parts[2]);
            let bytes = if enc == "B" {
                base64::engine::general_purpose::STANDARD.decode(text).unwrap_or_default()
            } else {
                qp(&text.replace('_', " "))
            };
            out.push_str(&if charset.contains("8859-1") || charset.contains("1252") { bytes.iter().map(|b| *b as char).collect() } else { String::from_utf8_lossy(&bytes).to_string() });
            rest = &parts[3][1..];
            rest = rest.strip_prefix(' ').filter(|r| r.starts_with("=?")).unwrap_or(rest);
        } else {
            out.push_str("=?");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn qp(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'=' && i + 2 < b.len() + 1 {
            if i + 2 < b.len() + 0 || i + 2 == b.len() {
                if let Ok(v) = u8::from_str_radix(std::str::from_utf8(&b[i + 1..(i + 3).min(b.len())]).unwrap_or(""), 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
            if b.get(i + 1) == Some(&b'\r') || b.get(i + 1) == Some(&b'\n') {
                i += if b.get(i + 1) == Some(&b'\r') { 3 } else { 2 };
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

/// Readable text from the first part of a body (quoted-printable and
/// simple HTML handled; quoted replies trimmed).
pub fn clean_body(raw: &str) -> String {
    let decoded = if raw.contains("=\r\n") || raw.contains("=\n") || raw.contains("=20") || raw.contains("=3D") { String::from_utf8_lossy(&qp(raw)).to_string() } else { raw.to_string() };
    let no_tags = regex::Regex::new(r"(?s)<style.*?</style>|<script.*?</script>|<[^>]+>").unwrap().replace_all(&decoded, " ").to_string();
    let mut lines = Vec::new();
    for l in no_tags.lines() {
        let t = l.trim();
        if t.starts_with('>') || t.starts_with("On ") && t.ends_with("wrote:") {
            break;
        }
        if t.starts_with("--") && t.len() > 10 && !t.contains(' ') {
            continue; // MIME boundary
        }
        if t.to_lowercase().starts_with("content-") {
            continue;
        }
        if !t.is_empty() {
            lines.push(t.to_string());
        }
    }
    lines.join(" ").replace("&nbsp;", " ").replace("&amp;", "&").chars().take(PREVIEW_BYTES).collect()
}

/// The newest `max` messages in INBOX (optionally unread only), read-only.
pub fn fetch(a: &Account, unread_only: bool, max: usize) -> Result<Vec<Mail>, String> {
    let mut c = Conn::open(a)?;
    c.cmd("EXAMINE INBOX")?;
    let search = c.cmd(if unread_only { "UID SEARCH UNSEEN" } else { "UID SEARCH ALL" })?;
    let mut uids: Vec<u32> = search.lines().filter_map(|l| l.strip_prefix("* SEARCH")).flat_map(|r| r.split_whitespace().filter_map(|x| x.parse().ok()).collect::<Vec<u32>>()).collect();
    uids.sort();
    let pick: Vec<u32> = uids.iter().rev().take(max.min(50)).cloned().collect();
    let mut out = Vec::new();
    for uid in pick {
        let r = c.cmd(&format!("UID FETCH {uid} (FLAGS BODY.PEEK[HEADER.FIELDS (FROM SUBJECT DATE)] BODY.PEEK[TEXT]<0.{PREVIEW_BYTES}>)"))?;
        let unread = !r.contains("\\Seen");
        let (hdr, body) = match r.find("BODY[TEXT]") {
            Some(i) => (&r[..i], &r[i..]),
            None => (r.as_str(), ""),
        };
        let body = body.split_once('\n').map(|(_, b)| b).unwrap_or("");
        out.push(Mail { uid, from: header(hdr, "From"), subject: header(hdr, "Subject"), date: header(hdr, "Date"), preview: clean_body(body), unread });
    }
    let _ = c.cmd("LOGOUT");
    Ok(out)
}

/// Mail that looks important: from saved contacts, or urgent wording.
pub fn important(mails: &[Mail], contacts: &[String]) -> Vec<Mail> {
    const WORDS: &[&str] = &["urgent", "asap", "important", "action required", "deadline", "today", "invoice", "payment due", "interview", "offer", "meeting", "reminder", "overdue", "security alert", "verify"];
    mails
        .iter()
        .filter(|m| {
            let f = m.from.to_lowercase();
            let s = format!("{} {}", m.subject, m.preview).to_lowercase();
            contacts.iter().any(|c| !c.is_empty() && f.contains(&c.to_lowercase())) || WORDS.iter().any(|w| s.contains(w))
        })
        .cloned()
        .collect()
}

/// "Arun Kumar <arun@x.test>" -> "Arun Kumar".
pub fn sender_name(from: &str) -> String {
    let f = from.trim();
    match f.split_once('<') {
        Some((n, _)) if !n.trim().is_empty() => n.trim().trim_matches('"').to_string(),
        _ => f.trim_matches(['<', '>']).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// A tiny IMAP server: checks the client stays read-only.
    fn server(mails: Vec<(&'static str, &'static str, bool)>) -> (u16, std::thread::JoinHandle<Vec<String>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let h = std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            let mut w = s.try_clone().unwrap();
            let mut r = BufReader::new(s);
            let mut seen = Vec::new();
            w.write_all(b"* OK IMAP4rev1 ready\r\n").unwrap();
            loop {
                let mut line = String::new();
                if r.read_line(&mut line).unwrap_or(0) == 0 {
                    break;
                }
                let (tag, cmd) = line.trim_end().split_once(' ').unwrap();
                seen.push(cmd.to_string());
                let up = cmd.to_uppercase();
                if up.starts_with("LOGIN") {
                    if cmd.contains("\"app-pass\"") {
                        w.write_all(format!("{tag} OK logged in\r\n").as_bytes()).unwrap();
                    } else {
                        w.write_all(format!("{tag} NO auth failed\r\n").as_bytes()).unwrap();
                    }
                } else if up.starts_with("EXAMINE") {
                    w.write_all(format!("* 2 EXISTS\r\n{tag} OK [READ-ONLY] done\r\n").as_bytes()).unwrap();
                } else if up.starts_with("UID SEARCH") {
                    let ids: Vec<String> = (1..=mails.len()).filter(|i| !up.contains("UNSEEN") || !mails[i - 1].2).map(|i| i.to_string()).collect();
                    w.write_all(format!("* SEARCH {}\r\n{tag} OK\r\n", ids.join(" ")).as_bytes()).unwrap();
                } else if up.starts_with("UID FETCH") {
                    let uid: usize = cmd.split_whitespace().nth(2).unwrap().parse().unwrap();
                    let (hdr, body, seen_flag) = mails[uid - 1];
                    let flags = if seen_flag { "\\Seen" } else { "" };
                    w.write_all(format!("* {uid} FETCH (UID {uid} FLAGS ({flags}) BODY[HEADER.FIELDS (FROM SUBJECT DATE)] {{{}}}\r\n{hdr} BODY[TEXT]<0> {{{}}}\r\n{body})\r\n{tag} OK\r\n", hdr.len(), body.len()).as_bytes()).unwrap();
                } else if up.starts_with("LOGOUT") {
                    w.write_all(format!("* BYE\r\n{tag} OK\r\n").as_bytes()).unwrap();
                    break;
                } else {
                    w.write_all(format!("{tag} BAD\r\n").as_bytes()).unwrap();
                }
            }
            seen
        });
        (port, h)
    }

    #[test]
    fn reads_unread_mail_read_only_and_decodes_headers() {
        let (port, h) = server(vec![
            ("From: \"Arun Kumar\" <arun@x.test>\r\nSubject: =?utf-8?B?VXJnZW50OiDgrprgrqTgrr/grpU=?=\r\nDate: Tue, 22 Dec 2026 10:00 +0530\r\n\r\n", "Hi Rahul,=0D=0APlease send the invoice today.\r\n> old quoted text\r\n", false),
            ("From: news@shop.test\r\nSubject: Weekly deals\r\n\r\n", "<p>Big <b>sale</b></p>", true),
        ]);
        let a = Account { host: "127.0.0.1".into(), port, user: "rahul@x.test".into(), password: "app-pass".into() };
        let m = fetch(&a, true, 10).unwrap();
        assert_eq!(m.len(), 1, "unread only");
        assert_eq!(sender_name(&m[0].from), "Arun Kumar");
        assert_eq!(m[0].subject, "Urgent: சதிக");
        assert!(m[0].preview.contains("Please send the invoice today") && !m[0].preview.contains("old quoted"), "{}", m[0].preview);
        let cmds = h.join().unwrap();
        assert!(cmds.iter().any(|c| c.starts_with("EXAMINE")), "read-only mailbox");
        assert!(!cmds.iter().any(|c| c.to_uppercase().contains("STORE") || c.to_uppercase().starts_with("SELECT")), "{cmds:?}");
        assert!(cmds.iter().filter(|c| c.contains("FETCH")).all(|c| c.contains("BODY.PEEK")), "never marks read");
        assert_eq!(important(&m, &[]).len(), 1);
    }

    #[test]
    fn a_wrong_password_and_injection_are_refused() {
        let (port, _h) = server(vec![]);
        let a = Account { host: "127.0.0.1".into(), port, user: "u".into(), password: "wrong".into() };
        assert!(fetch(&a, true, 5).unwrap_err().contains("refused the login"));
        assert!(q("a\r\nb").is_err());
        assert_eq!(decode_words("=?iso-8859-1?Q?caf=E9?= time"), "café time");
        assert_eq!(clean_body("<html><style>x{}</style><p>Hello&nbsp;there</p></html>"), "Hello there");
    }
}
