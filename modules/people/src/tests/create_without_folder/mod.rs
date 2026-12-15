use super::*;
use std::cell::RefCell;

const ID: &str = "11111111-1111-4111-8111-111111111111";

/// Host for an account that has not chosen a People folder.
#[derive(Default)]
struct NoFolder {
    calls: RefCell<Vec<String>>,
    tables: RefCell<Vec<String>>,
}
impl Host for NoFolder {
    fn call(
        &self,
        port: &str,
        operation: &str,
        resource: &str,
        parameters: Value,
    ) -> Result<Value> {
        self.calls.borrow_mut().push(format!("{port}.{operation}"));
        match (port, operation) {
            ("vault", "notes.status") => Ok(json!({"available": false})),
            ("context", "uuid") => Ok(json!({"id": ID})),
            ("context", "read") => Ok(json!({"now": "2026-12-04T00:00:00.000Z"})),
            ("db", "query") => {
                self.tables
                    .borrow_mut()
                    .push(format!("{resource} {parameters}"));
                Ok(json!([{"id": ID, "display_name": "Parity Person", "status": "active"}]))
            }
            // Any other vault call is the failure a fresh install hit (HTTP 500).
            ("vault", _) => Err(Error::new("People notes folder is not configured")),
            _ => Err(Error::new(format!("Unexpected call {port}.{operation}"))),
        }
    }
}

#[test]
fn create_without_a_people_folder_records_the_person_and_skips_notes() {
    let host = NoFolder::default();
    let input = CreateNote {
        display_name: "Parity Person".into(),
        aliases: vec!["PP".into()],
        emails: vec!["pp@example.com".into()],
        phones: vec![],
    };
    let result = NotesService::new(&host).create_for_route(&input).unwrap();
    assert_eq!(result["person"]["id"], ID);
    assert_eq!(result["notePath"], Value::Null);
    // The person row and both contact values are stored.
    let queries = host.tables.borrow().join("\n");
    assert!(queries.contains("Parity Person"), "{queries}");
    assert!(queries.contains("pp@example.com"), "{queries}");
    assert!(queries.contains("\"PP\""), "{queries}");
    assert!(!host
        .calls
        .borrow()
        .iter()
        .any(|c| c.starts_with("vault.notes.read")));
}
