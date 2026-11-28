CREATE TABLE IF NOT EXISTS circles(
  network_name TEXT PRIMARY KEY, secret TEXT NOT NULL,
  code TEXT UNIQUE, code_state TEXT NOT NULL DEFAULT 'active', -- active|used|expired|revoked
  code_expires_at INTEGER NOT NULL, roster_version INTEGER NOT NULL DEFAULT 1,
  created_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS devices(
  network_name TEXT NOT NULL, hostname TEXT NOT NULL,
  display_name TEXT NOT NULL, platform TEXT NOT NULL DEFAULT '',
  virtual_ipv4 TEXT NOT NULL, device_token TEXT NOT NULL UNIQUE,
  joined_at INTEGER NOT NULL, last_seen_at INTEGER,
  device_uid TEXT NOT NULL DEFAULT '',
  PRIMARY KEY(network_name, hostname));
