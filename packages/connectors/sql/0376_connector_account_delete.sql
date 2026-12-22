-- JS-727: a person can delete a connection. Deleting removes the account row (and with it the
-- sealed secret), its saved email and calendar copies (those tables already cascade from
-- connector_accounts), and the email-refresh bookkeeping rows that pointed at it.

-- The refresh bookkeeping foreign key had no delete action, so it would refuse the delete.
DO $$
DECLARE
  fk text;
BEGIN
  SELECT conname INTO fk
  FROM pg_constraint
  WHERE conrelid = 'app.connector_email_refresh_accounts'::regclass
    AND confrelid = 'app.connector_accounts'::regclass
    AND contype = 'f';
  IF fk IS NOT NULL THEN
    EXECUTE format(
      'ALTER TABLE app.connector_email_refresh_accounts DROP CONSTRAINT %I', fk);
  END IF;
END $$;

ALTER TABLE app.connector_email_refresh_accounts
  ADD CONSTRAINT connector_email_refresh_accounts_account_fkey
  FOREIGN KEY (account_id, owner_user_id)
  REFERENCES app.connector_accounts(id, owner_user_id) ON DELETE CASCADE;

GRANT DELETE ON app.connector_accounts TO jarvis_app_runtime;

DROP POLICY IF EXISTS connector_accounts_delete ON app.connector_accounts;

CREATE POLICY connector_accounts_delete
ON app.connector_accounts
FOR DELETE
TO jarvis_app_runtime
USING (
  app.current_actor_user_id() IS NOT NULL
  AND owner_user_id = app.current_actor_user_id()
);
