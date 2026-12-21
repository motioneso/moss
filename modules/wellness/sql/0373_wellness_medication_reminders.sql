CREATE TABLE app.wellness_medication_reminders (
  id UUID PRIMARY KEY,
  owner_user_id UUID NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  state JSONB NOT NULL
);
