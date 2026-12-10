CREATE TEMP TABLE _mac_host_downgrade (safe INTEGER NOT NULL CHECK(safe=1));
INSERT INTO _mac_host_downgrade SELECT NOT EXISTS (SELECT 1 FROM mac_computer_bindings);
DROP TABLE _mac_host_downgrade;
DROP TABLE mac_execution_accounts;
DROP TABLE mac_agent_workspaces;
DROP TABLE mac_computer_bindings;
