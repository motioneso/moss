//! A generated pending account for the disposable backup-screen instance.
use super::{db, live, required};
use serde_json::{json, Value};
use std::path::PathBuf;

pub fn seed(args: &[String]) -> Result<Value, String> {
    let instance = PathBuf::from(required(args, "--instance")?);
    let email = format!(
        "backup-member-{}@example.test",
        hex::encode(rand::random::<[u8; 16]>())
    );
    let mut client = live(&instance)?;
    let mut transaction = client.transaction().map_err(db)?;
    let row = transaction.query_one(
        "INSERT INTO app.users (id, name, email, email_verified, created_at, updated_at, is_instance_admin, status) \
         VALUES (gen_random_uuid(), 'Backup fixture member', $1, false, now(), now(), false, 'pending') \
         RETURNING id::text", &[&email],
    ).map_err(db)?;
    let id: String = row.get(0);
    // Reuse the generated owner's test password for a real member sign-in after approval.
    let copied = transaction.execute(
        "INSERT INTO app.auth_accounts (id, account_id, provider_id, user_id, password, created_at, updated_at) \
         SELECT gen_random_uuid(), $1::text, 'credential', $1::text::uuid, a.password, now(), now() \
         FROM app.auth_accounts a JOIN app.users u ON u.id = a.user_id \
         WHERE u.is_bootstrap_owner AND a.provider_id = 'credential' LIMIT 1", &[&id],
    ).map_err(db)?;
    if copied != 1 {
        return Err("fixture owner credential missing".into());
    }
    transaction.commit().map_err(db)?;
    Ok(json!({"id":id,"email":email}))
}
