//! Outil de développement : déclenche l'action « refaire seulement la copie » ou « renvoyer » sur un message d'une base existante, exactement
//! comme les boutons de l'historique (l'application en cours d'exécution traite ensuite la file).
//!
//! Usage : cargo run -p mailbridge-core --example store_action -- <chemin de la base> <redo-copy|resend> <identifiant du message>

use mailbridge_core::store::Store;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [db, action, id] = args.as_slice() else {
        eprintln!("usage: store_action <db path> <redo-copy|resend> <message id>");
        std::process::exit(2);
    };
    let store = Store::open(std::path::Path::new(db)).expect("open database");
    let id: i64 = id.parse().expect("message id");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    match action.as_str() {
        "redo-copy" => store.redo_copy(id, now).expect("redo copy"),
        "resend" => store.resend_transport(id, now, true).expect("resend"),
        other => panic!("unknown action {other}"),
    }
    println!("{action} queued for message {id}");
}
