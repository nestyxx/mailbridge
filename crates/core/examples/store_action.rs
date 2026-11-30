//! Developer tool: triggers the "redo only the copy" or "resend" action on a message of an existing database, exactly
//! like the buttons of the history do (the running app then processes the queue).
//!
//! Usage: cargo run -p mailbridge-core --example store_action -- <db path> <redo-copy|resend> <message id>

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
