mod agent_teams;
mod authentication;
mod computer_executions;
mod computers;
mod fixture_completion;
mod native_binding;
mod native_execution;
mod native_fixture_completion;
mod preparation;
mod provider_registration;
mod standalone;
mod teams;

#[path = "../support/authentication.rs"]
mod fixture_auth;
#[path = "../support/legacy.rs"]
mod legacy;
#[path = "../support/mod.rs"]
mod support;
#[path = "../support/tasks.rs"]
mod tasks;
