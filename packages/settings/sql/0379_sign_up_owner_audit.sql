-- Sign-up saves the first account, its password and its owner audit entry in one transaction on
-- the auth role. The function writes only the fixed owner entry (see 0095).

GRANT EXECUTE ON FUNCTION app.record_bootstrap_owner_audit_event(uuid, uuid, text)
  TO jarvis_auth_runtime;
