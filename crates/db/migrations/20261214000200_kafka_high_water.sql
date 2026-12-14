-- Broker acknowledgements let idle consumers skip empty partitions. Periodic
-- probing also discovers records written outside the relay.
ALTER TABLE kafka_partition_leases
    ADD COLUMN high_water bigint NOT NULL DEFAULT 0,
    ADD COLUMN probed_at timestamptz NOT NULL DEFAULT '-infinity';
