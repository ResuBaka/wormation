-- Reserve deleted conversation IDs until normal expiry to reject retries of the first send.
ALTER TABLE workflow_conversations ADD COLUMN deleted boolean NOT NULL DEFAULT false;
