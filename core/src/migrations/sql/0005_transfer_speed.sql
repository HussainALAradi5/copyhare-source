-- Which transfer goes first, and its speed limit in bytes per second, 0 for none
-- (copyhare-docs: decisions/product/0020-priority-and-speed-limit.md).
ALTER TABLE transfer_jobs ADD COLUMN goes_first INTEGER NOT NULL DEFAULT 0;
ALTER TABLE transfer_jobs ADD COLUMN speed_limit INTEGER NOT NULL DEFAULT 0;
