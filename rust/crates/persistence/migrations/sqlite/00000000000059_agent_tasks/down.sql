CREATE TEMP TABLE agent_tasks_down_guard (empty INTEGER NOT NULL CHECK(empty=0));
INSERT INTO agent_tasks_down_guard SELECT count(*) FROM agent_task_commands;
INSERT INTO agent_tasks_down_guard SELECT count(*) FROM agent_tasks;
DROP TABLE agent_tasks_down_guard;
DROP TABLE agent_task_commands;
DROP TABLE agent_tasks;
