//! Outil de développement : inspecte (en lecture seule) les Éléments envoyés d'une boîte avec le compte Microsoft 365 connecté d'une
//! base MailBridge existante. Sert à comparer un vrai message envoyé avec les copies que fait MailBridge.
//! Affiche les identifiants de message, l'état de brouillon et quelques propriétés MAPI ; jamais le corps des messages.
//!
//! Usage : cargo run -p mailbridge-core --example graph_probe -- <chemin de la base> <boîte> <sous-chaîne de l'objet>

#[cfg(windows)]
fn main() {
    use std::sync::Arc;

    use mailbridge_core::graph::TokenProvider;
    use mailbridge_core::engine::M365Tokens;
    use mailbridge_core::secrets::KeyringSecrets;
    use mailbridge_core::store::Store;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let attach_kb: usize = args.get(4).and_then(|v| v.parse().ok()).unwrap_or(0);
    let (db, mailbox, needle, patch) = match args.as_slice() {
        [a, b, c] => (a, b, c, None),
        [a, b, c, v] | [a, b, c, v, _] => (a, b, c, Some(v.clone())),
        _ => {
            eprintln!("usage: graph_probe <db path> <mailbox> <subject substring> [set 0x0E07 to value on the matches]");
            std::process::exit(2);
        }
    };
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let store = Arc::new(Store::open(std::path::Path::new(db)).expect("open database"));
        let account = store.list_accounts().unwrap().into_iter().find(|a| a.kind == "m365").expect("no Microsoft 365 account");
        let tokens = M365Tokens::new(store, Arc::new(KeyringSecrets::new("MailBridge")));
        let token = tokens.access_token(&account.id).await.expect("token");
        if needle == "create" {
            // Expérience : créer un message dans les Éléments envoyés à partir de JSON avec les indicateurs MAPI définis À LA CRÉATION.
            let flags = patch.clone().unwrap_or_else(|| "1025".into());
            use base64::Engine as _;
            let attachments: Vec<serde_json::Value> = if attach_kb > 0 {
                vec![serde_json::json!({
                    "@odata.type": "#microsoft.graph.fileAttachment",
                    "name": "probe.bin",
                    "contentType": "application/octet-stream",
                    "contentBytes": base64::engine::general_purpose::STANDARD.encode(vec![b'x'; attach_kb * 1024])
                })]
            } else {
                vec![]
            };
            let mut body = serde_json::json!({
                "subject": format!("MailBridge test probe JSON flags={flags} attach={attach_kb}KB"),
                "body": {"contentType": "text", "content": "probe"},
                "from": {"emailAddress": {"address": mailbox}},
                "toRecipients": [{"emailAddress": {"address": std::env::var("MAILBRIDGE_PROBE_TO").expect("set MAILBRIDGE_PROBE_TO to your own test address")}}],
                "singleValueExtendedProperties": [
                    {"id": "Integer 0x0E07", "value": flags},
                    {"id": "SystemTime 0x0039", "value": "2026-11-30T12:00:00Z"},
                    {"id": "SystemTime 0x0E06", "value": "2026-11-30T12:00:00Z"},
                    {"id": "String 0x1035", "value": "<probe-id-12345@mailbridge.local>"}
                ]
            });
            if !attachments.is_empty() {
                body["attachments"] = serde_json::Value::Array(attachments);
            }
            let r = reqwest::Client::new()
                .post(format!("https://graph.microsoft.com/v1.0/users/{mailbox}/mailFolders/sentitems/messages"))
                .bearer_auth(&token)
                .json(&body)
                .send()
                .await
                .expect("create");
            let st = r.status();
            let txt = r.text().await.unwrap_or_default();
            println!("create -> HTTP {st} {}", &txt[..txt.len().min(300)]);
            return;
        }
        let props = ["Integer 0x0E07", "Integer 0x1080", "Integer 0x1081", "Integer 0x0E17", "Integer 0x3FDE", "Integer 0x0036", "SystemTime 0x0039", "SystemTime 0x0E06"];
        let filter = props.iter().map(|p| format!("id eq '{p}'")).collect::<Vec<_>>().join(" or ");
        let url = format!("https://graph.microsoft.com/v1.0/users/{mailbox}/mailFolders/sentitems/messages");
        let resp = reqwest::Client::new()
            .get(url)
            .bearer_auth(&token)
            .query(&[
                ("$top", "30"),
                ("$orderby", "receivedDateTime desc"),
                ("$select", "id,subject,isDraft,isRead,hasAttachments,receivedDateTime,sentDateTime,from,sender,internetMessageId"),
                ("$expand", &format!("singleValueExtendedProperties($filter={filter})")),
            ])
            .send()
            .await
            .expect("request");
        let status = resp.status();
        let body: serde_json::Value = resp.json().await.unwrap_or_default();
        if !status.is_success() {
            println!("HTTP {status}: {body}");
            return;
        }
        if needle == "cleanup" {
            // Ne supprime que ce que les tests de MailBridge ont laissé : les messages « probe » et les copies en brouillon de « MailBridge test ».
            for m in body["value"].as_array().cloned().unwrap_or_default() {
                let subject = m["subject"].as_str().unwrap_or("");
                let ours = subject.starts_with("MailBridge test probe") || (subject.starts_with("MailBridge test") && m["isDraft"] == true);
                if !ours {
                    continue;
                }
                let id = m["id"].as_str().unwrap_or("");
                let r = reqwest::Client::new().delete(format!("https://graph.microsoft.com/v1.0/users/{mailbox}/messages/{id}")).bearer_auth(&token).send().await.expect("delete");
                println!("deleted {subject:?} -> HTTP {}", r.status());
            }
            return;
        }
        for m in body["value"].as_array().cloned().unwrap_or_default() {
            let subject = m["subject"].as_str().unwrap_or("");
            if !subject.to_lowercase().contains(&needle.to_lowercase()) {
                continue;
            }
            println!("--- {subject}");
            if let Some(v) = patch.as_ref().filter(|_| subject.starts_with("MailBridge test")) {
                let id = m["id"].as_str().unwrap_or("");
                let r = reqwest::Client::new()
                    .patch(format!("https://graph.microsoft.com/v1.0/users/{mailbox}/messages/{id}"))
                    .bearer_auth(&token)
                    .json(&serde_json::json!({"singleValueExtendedProperties": [{"id": "Integer 0x0E07", "value": v}]}))
                    .send()
                    .await
                    .expect("patch");
                println!("  PATCH 0x0E07={v} -> HTTP {}", r.status());
            }
            println!("  id={}...  isDraft={} isRead={} hasAttachments={}", &m["id"].as_str().unwrap_or("")[..24.min(m["id"].as_str().unwrap_or("").len())], m["isDraft"], m["isRead"], m["hasAttachments"]);
            println!("  received={} sent={} internetMessageId={}", m["receivedDateTime"], m["sentDateTime"], m["internetMessageId"]);
            println!("  from={} sender={}", m["from"]["emailAddress"]["address"], m["sender"]["emailAddress"]["address"]);
            for p in m["singleValueExtendedProperties"].as_array().cloned().unwrap_or_default() {
                println!("  {} = {}", p["id"].as_str().unwrap_or(""), p["value"].as_str().unwrap_or(""));
            }
        }
    });
}

#[cfg(not(windows))]
fn main() {
    eprintln!("this tool needs the Windows Credential Manager");
}
