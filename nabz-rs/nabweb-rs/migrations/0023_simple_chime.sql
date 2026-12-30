-- A live preview may already have the column without a migration record.
ALTER TABLE nabclockd_config ADD COLUMN IF NOT EXISTS simple_chime boolean NOT NULL DEFAULT false;
