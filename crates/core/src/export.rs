//! Export CSV de l'historique.

use crate::model::MessageRecord;

/// Une cellule CSV. Entre guillemets si nécessaire ; les cellules qu'un tableur interpréterait comme une formule sont neutralisées.
fn cell(s: &str) -> String {
    let s = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{s}") } else { s.to_string() };
    if s.contains([',', '"', '\n', '\r', ';']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
}

fn when(t: Option<i64>) -> String {
    t.map(crate::time::iso).unwrap_or_default()
}

pub fn messages_csv(rows: &[MessageRecord]) -> String {
    let mut out = String::from("id,received_at,profile,from,recipients,subject,size,attachments,transport_status,transport_attempts,sent_at,transport_error,copy_status,copy_attempts,copied_at,copy_error,provider_status\r\n");
    for m in rows {
        let line = [
            m.id.to_string(),
            crate::time::iso(m.received_at),
            m.profile_id.clone(),
            m.header_from.clone(),
            m.recipients.join(" "),
            m.subject.clone(),
            m.size.to_string(),
            m.attachments.to_string(),
            m.transport_status.as_str().into(),
            m.transport_attempts.to_string(),
            when(m.sent_at),
            m.transport_error.clone().unwrap_or_default(),
            m.copy_status.as_str().into(),
            m.copy_attempts.to_string(),
            when(m.copied_at),
            m.copy_error.clone().unwrap_or_default(),
            m.provider_status.clone().unwrap_or_default(),
        ];
        out.push_str(&line.iter().map(|c| cell(c)).collect::<Vec<_>>().join(","));
        out.push_str("\r\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    fn rec(subject: &str) -> MessageRecord {
        MessageRecord {
            id: 1, profile_id: "p".into(), received_at: 0, mail_from: "a@x.test".into(), recipients: vec!["b@x.test".into(), "c@x.test".into()],
            subject: subject.into(), header_from: "a@x.test".into(), message_id: String::new(), size: 10, attachments: 0,
            transport_status: TransportStatus::Sent, transport_attempts: 1, transport_next_at: 0, transport_error: None, provider_message_id: None,
            sent_at: Some(60), copy_status: CopyStatus::NotRequired, copy_attempts: 0, copy_next_at: 0, copy_error: None, copied_at: None, provider_status: None,
        }
    }

    #[test]
    fn escapes_quotes_commas_and_formulas() {
        let csv = messages_csv(&[rec("Invoice, \"urgent\""), rec("=HYPERLINK(\"http://x\")")]);
        let lines: Vec<&str> = csv.split("\r\n").collect();
        assert!(lines[1].contains("\"Invoice, \"\"urgent\"\"\""));
        assert!(lines[2].contains("'=HYPERLINK"), "formula neutralised: {}", lines[2]);
        assert!(lines[1].starts_with("1,1970-01-01T00:00:00Z,p,a@x.test,b@x.test c@x.test,"));
    }
}
