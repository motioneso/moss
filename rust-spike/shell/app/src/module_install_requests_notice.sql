-- Lets a member who owns an install request notify active administrators about it, and nothing
-- else. Every other recipient-only rule on app.notifications stays in force; RLS combines this
-- permissive policy with them using OR.
DROP POLICY IF EXISTS notifications_insert_install_request ON app.notifications;
CREATE POLICY notifications_insert_install_request
ON app.notifications
FOR INSERT
TO jarvis_app_runtime
WITH CHECK (
  app.current_actor_user_id() IS NOT NULL
  AND actor_user_id = app.current_actor_user_id()
  AND recipient_user_id <> actor_user_id
  AND title = 'Module install request'
  AND href = '/settings/modules'
  AND urgency = 'normal'
  AND NOT app.current_actor_is_admin()
  AND module_id = 'moss-install-requests'
  AND event_key IS NOT NULL
  AND app.owner_is_active_admin(recipient_user_id)
  AND EXISTS (
    SELECT 1 FROM moss_modules.install_requests r
    WHERE r.id::text = event_key AND r.owner_account_id = app.current_actor_user_id()
      AND r.operation_id IS NULL AND r.declined_at IS NULL
  )
);
