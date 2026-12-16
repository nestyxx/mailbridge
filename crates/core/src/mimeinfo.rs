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

/// Caractère Windows-1252 d'un octet (les 0x80-0x9F diffèrent d'ISO-8859-1 ; les cases non définies restent des caractères de contrôle).
fn cp1252(octet: u8) -> char {
    const HAUT: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž', '\u{8F}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›',
        'œ', '\u{9D}', 'ž', 'Ÿ',
    ];
    match octet {
        0x80..=0x9F => HAUT[(octet - 0x80) as usize],
        _ => octet as char,
    }
}

/// Texte d'une valeur d'en-tête brute : UTF-8 si c'est valide, sinon Windows-1252 (ce que Sage envoie).
fn decoder_valeur(octets: &[u8]) -> String {
    match std::str::from_utf8(octets) {
        Ok(s) => s.to_string(),
        Err(_) => octets.iter().map(|&b| cp1252(b)).collect(),
    }
}

/// Valeur d'en-tête dont les mots non ASCII sont remplacés par des mots codés RFC 2047 (UTF-8, base64, 45 octets de texte au plus
/// chacun). Une suite de mots non ASCII devient un seul texte codé (espaces compris).
fn encoder_valeur(texte: &str) -> String {
    use base64::Engine as _;
    let mut morceaux: Vec<String> = vec![];
    let mut suite: Vec<&str> = vec![];
    let vider = |suite: &mut Vec<&str>, morceaux: &mut Vec<String>| {
        if suite.is_empty() {
            return;
        }
        let joint = suite.join(" ");
        suite.clear();
        let mut courant = String::new();
        for c in joint.chars() {
            if courant.len() + c.len_utf8() > 45 {
                morceaux.push(format!("=?UTF-8?B?{}?=", base64::engine::general_purpose::STANDARD.encode(&courant)));
                courant.clear();
            }
            courant.push(c);
        }
        morceaux.push(format!("=?UTF-8?B?{}?=", base64::engine::general_purpose::STANDARD.encode(&courant)));
    };
    for mot in texte.split(' ') {
        if mot.is_ascii() {
            vider(&mut suite, &mut morceaux);
            morceaux.push(mot.to_string());
        } else {
            suite.push(mot);
        }
    }
    vider(&mut suite, &mut morceaux);
    morceaux.join(" ")
}

/// Recode en mots codés RFC 2047 (UTF-8) les en-têtes du message qui contiennent des octets non ASCII. Sage, par exemple, écrit
/// `SUBJECT: Dernière relance` avec l'octet brut 0xE8 (Windows-1252) : sans ce recodage, Exchange et Brevo le prennent pour de
/// l'UTF-8 invalide et l'objet arrive avec des « � ». Une valeur en UTF-8 valide est recodée de la même façon ; les valeurs en
/// Windows-1252 sont d'abord converties. Les en-têtes ASCII, le corps et les en-têtes des parties MIME restent intacts octet pour octet.
pub fn encoder_en_tetes(raw: &[u8]) -> Vec<u8> {
    let crlf = raw.windows(2).any(|w| w == b"\r\n");
    let eol: &[u8] = if crlf { b"\r\n" } else { b"\n" };
    let sep: &[u8] = if crlf { b"\r\n\r\n" } else { b"\n\n" };
    let fin_en_tetes = raw.windows(sep.len()).position(|w| w == sep).map(|i| i + eol.len()).unwrap_or(raw.len());
    let (tete, reste) = raw.split_at(fin_en_tetes);
    if tete.is_ascii() {
        return raw.to_vec();
    }
    // En-têtes logiques : les lignes repliées (qui commencent par une espace ou une tabulation) suivent leur en-tête.
    let mut logiques: Vec<Vec<u8>> = vec![];
    for ligne in tete.split_inclusive(|&b| b == b'\n') {
        match logiques.last_mut() {
            Some(dernier) if ligne.starts_with(b" ") || ligne.starts_with(b"\t") => dernier.extend_from_slice(ligne),
            _ => logiques.push(ligne.to_vec()),
        }
    }
    let mut out = Vec::with_capacity(raw.len() + 64);
    for en_tete in logiques {
        let Some(deux_points) = en_tete.iter().position(|&b| b == b':').filter(|_| !en_tete.is_ascii()) else {
            out.extend_from_slice(&en_tete);
            continue;
        };
        let (nom, valeur) = en_tete.split_at(deux_points);
        let texte = decoder_valeur(&valeur[1..]);
        let plat = texte.split(['\r', '\n']).map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
        out.extend_from_slice(nom);
        out.extend_from_slice(b": ");
        out.extend_from_slice(encoder_valeur(&plat).as_bytes());
        out.extend_from_slice(eol);
    }
    out.extend_from_slice(reste);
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

    #[test]
    fn un_objet_en_windows_1252_brut_comme_celui_de_sage_est_recode_en_utf_8() {
        let raw = b"MIME-version: 1.0\r\nSUBJECT: Derni\xe8re relance - Facture en attente FB7620\r\nContent-Type: text/plain; charset=\"iso-8859-1\"\r\n\r\nPi\xe8ce jointe\r\n";
        let out = encoder_en_tetes(raw);
        let tete = &out[..out.windows(4).position(|w| w == b"\r\n\r\n").unwrap()];
        assert!(tete.is_ascii(), "les en-têtes sont désormais en ASCII pur");
        assert_eq!(inspect(&out).subject, "Dernière relance - Facture en attente FB7620");
        assert!(out.ends_with(b"\r\n\r\nPi\xe8ce jointe\r\n"), "le corps reste intact octet pour octet");
        let texte = String::from_utf8_lossy(&out);
        assert!(texte.contains("MIME-version: 1.0\r\n") && texte.contains("Content-Type: text/plain; charset=\"iso-8859-1\"\r\n"), "les autres en-têtes sont intacts");
    }

    #[test]
    fn un_message_sans_octet_non_ascii_dans_les_en_tetes_ne_change_pas() {
        let raw = b"Subject: Facture\r\nFrom: a@example.test\r\n\r\nCorps \xe9\r\n";
        assert_eq!(encoder_en_tetes(raw), raw.to_vec());
    }

    #[test]
    fn utf_8_brut_les_euros_les_en_tetes_replies_et_les_objets_longs_sont_recodes() {
        // UTF-8 brut, avec « € » (0x80 en Windows-1252) et un en-tête replié sur deux lignes.
        let raw = "Subject: Facture 12 € à régler\r\nX-Note: premier mot\r\n suite Été\r\nTo: a@example.test\r\n\r\ncorps".as_bytes();
        let out = encoder_en_tetes(raw);
        assert!(out[..out.windows(4).position(|w| w == b"\r\n\r\n").unwrap()].is_ascii());
        assert_eq!(inspect(&out).subject, "Facture 12 € à régler");
        let texte = String::from_utf8(out.clone()).unwrap();
        assert!(texte.contains("\r\nTo: a@example.test\r\n") && texte.ends_with("\r\n\r\ncorps"));
        // Objet long : plusieurs mots codés, jamais coupés au milieu d'un caractère.
        let long = format!("Subject: {}\r\n\r\nx", "é".repeat(120));
        let out = encoder_en_tetes(long.as_bytes());
        assert_eq!(inspect(&out).subject, "é".repeat(120));
        assert!(String::from_utf8(out).unwrap().lines().next().unwrap().matches("=?UTF-8?B?").count() >= 3);
    }

    #[test]
    fn les_fins_de_ligne_lf_sont_respectees() {
        let raw = b"Subject: R\xe9ponse\n\ncorps";
        let out = encoder_en_tetes(raw);
        assert!(out.starts_with(b"Subject: =?UTF-8?B?") && out.ends_with(b"?=\n\ncorps"), "{}", String::from_utf8_lossy(&out));
        assert_eq!(inspect(&out).subject, "Réponse");
    }
}
