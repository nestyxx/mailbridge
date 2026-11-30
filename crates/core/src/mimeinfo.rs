//! Minimal MIME inspection: just enough metadata for the queue and the history.
//! The raw bytes are never modified; providers send them as received.

use mail_parser::MessageParser;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MimeInfo {
    pub subject: String,
    /// Address of the `From:` header (display name stripped).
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
    fn garbage_gives_defaults() {
        let i = inspect(b"");
        assert_eq!(i.attachments, 0);
    }
}
