//! Inspection MIME minimale : juste assez de métadonnées pour la file et l'historique.
//! Les octets bruts ne sont jamais modifiés ; les fournisseurs les envoient tels que reçus.

use mail_parser::MessageParser;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MimeInfo {
    pub subject: String,
    /// Adresse de l'en-tête `From:` (nom affiché retiré).
    pub from: String,
    pub message_id: String,
    pub attachments: i64,
}

pub fn inspect(raw: &[u8]) -> MimeInfo {
    let Some(msg) = MessageParser::default().parse(raw) else {
        return MimeInfo::default();
    };
    MimeInfo {
        subject: msg.subject().unwrap_or("").to_string(),
        from: msg.from().and_then(|a| a.first()).and_then(|a| a.address()).unwrap_or("").to_string(),
        message_id: msg.message_id().map(|id| format!("<{id}>")).unwrap_or_default(),
        attachments: msg.attachments().count() as i64,
    }
}

/// Nom affiché d'un en-tête `From:` : entre guillemets s'il est en ASCII, codé RFC 2047 sinon.
fn display_name(name: &str) -> String {
    use base64::Engine as _;
    if name.is_ascii() {
        format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        format!("=?UTF-8?B?{}?=", base64::engine::general_purpose::STANDARD.encode(name))
    }
}

/// Réécrit l'en-tête `From:` d'un message brut (et rien d'autre : corps, pièces jointes et autres en-têtes restent intacts).
/// L'expéditeur d'origine est conservé dans `Reply-To:` s'il diffère et qu'il n'y en a pas, pour que les réponses lui parviennent.
pub fn rewrite_from(raw: &[u8], name: Option<&str>, email: &str) -> Vec<u8> {
    let crlf = raw.windows(2).any(|w| w == b"\r\n");
    let eol: &[u8] = if crlf { b"\r\n" } else { b"\n" };
    let sep: &[u8] = if crlf { b"\r\n\r\n" } else { b"\n\n" };
    let head_end = raw.windows(sep.len()).position(|w| w == sep).map(|i| i + eol.len()).unwrap_or(raw.len());
    let (head, rest) = raw.split_at(head_end);
    let original = inspect(raw).from;

    let mut kept: Vec<&[u8]> = vec![];
    let mut in_from = false;
    let mut has_reply_to = false;
    for line in head.split_inclusive(|&b| b == b'\n') {
        let lower = line.to_ascii_lowercase();
        if lower.starts_with(b"from:") {
            in_from = true;
            continue;
        }
        if in_from && (line.starts_with(b" ") || line.starts_with(b"\t")) {
            continue; // suite repliée de l'en-tête From
        }
        in_from = false;
        if lower.starts_with(b"reply-to:") {
            has_reply_to = true;
        }
        kept.push(line);
    }
    let from = match name.map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => format!("From: {} <{email}>", display_name(n)),
        None => format!("From: {email}"),
    };
    let mut out = Vec::with_capacity(raw.len() + 128);
    out.extend_from_slice(from.as_bytes());
    out.extend_from_slice(eol);
    if !has_reply_to && !original.is_empty() && !original.eq_ignore_ascii_case(email) {
        out.extend_from_slice(format!("Reply-To: {original}").as_bytes());
        out.extend_from_slice(eol);
    }
    for l in kept {
        out.extend_from_slice(l);
    }
    out.extend_from_slice(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_headers_and_counts_attachments() {
        let raw = b"From: \"Billing\" <billing@example.test>\r\nTo: a@example.test\r\nSubject: Invoice 42\r\nMessage-ID: <abc@example.test>\r\n\
MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=XX\r\n\r\n--XX\r\nContent-Type: text/plain\r\n\r\nHello\r\n\
--XX\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; filename=\"i.pdf\"\r\nContent-Transfer-Encoding: base64\r\n\r\nSGVsbG8=\r\n--XX--\r\n";
        let i = inspect(raw);
        assert_eq!(i.subject, "Invoice 42");
        assert_eq!(i.from, "billing@example.test");
        assert_eq!(i.message_id, "<abc@example.test>");
        assert_eq!(i.attachments, 1);
    }

    #[test]
    fn rewrites_the_from_header_and_keeps_the_rest_byte_for_byte() {
        let raw = b"Received: x\r\nFrom: \"Old Name\"\r\n <old@example.test>\r\nTo: a@example.test\r\nSubject: S\r\n\r\nFrom: not a header\r\nbody";
        let out = rewrite_from(raw, Some("Billing"), "new@example.test");
        let text = String::from_utf8(out.clone()).unwrap();
        assert!(text.starts_with("From: \"Billing\" <new@example.test>\r\nReply-To: old@example.test\r\nReceived: x\r\nTo: a@example.test\r\n"), "{text}");
        assert!(text.ends_with("\r\n\r\nFrom: not a header\r\nbody"), "body untouched");
        assert!(!text.contains("old@example.test>\r\n <"), "folded old From removed entirely");
        let i = inspect(&out);
        assert_eq!((i.from.as_str(), i.subject.as_str()), ("new@example.test", "S"));
    }

    #[test]
    fn rewrite_handles_missing_from_existing_reply_to_same_address_and_non_ascii_names() {
        let no_from = b"To: a@example.test\nSubject: S\n\nbody";
        let out = String::from_utf8(rewrite_from(no_from, None, "x@example.test")).unwrap();
        assert!(out.starts_with("From: x@example.test\nTo:") && !out.contains("Reply-To"), "{out}");
        let has_rt = b"From: o@example.test\r\nReply-To: boss@example.test\r\n\r\nb";
        let out = String::from_utf8(rewrite_from(has_rt, None, "x@example.test")).unwrap();
        assert_eq!(out.matches("Reply-To:").count(), 1, "an existing Reply-To is kept as is");
        let same = b"From: X@Example.test\r\n\r\nb";
        assert!(!String::from_utf8(rewrite_from(same, None, "x@example.test")).unwrap().contains("Reply-To"));
        let out = String::from_utf8(rewrite_from(same, Some("Société Générale"), "x@example.test")).unwrap();
        assert!(out.starts_with("From: =?UTF-8?B?"), "{out}");
        assert_eq!(inspect(out.as_bytes()).from, "x@example.test");
    }

    #[test]
    fn garbage_gives_defaults() {
        let i = inspect(b"");
        assert_eq!(i.attachments, 0);
    }
}
