use super::*;

type TestError = Box<dyn std::error::Error + Send + Sync>;

pub(in crate::computers) async fn pat_contract(
    store: &Store,
    owner: &SecretDigest,
    stranger: &SecretDigest,
    agent: &str,
    now: i64,
) -> Result<(), TestError> {
    let register = |actor, request_id| async move {
        let secret = ExternalSecret::new(format!("ghp_fixture_{request_id}").into_bytes())?;
        let GitHubPatRegistration::Verify { owner_id } = store
            .prepare_github_pat_registration(actor, request_id, &secret, now)
            .await?
        else {
            return Err("expected a new registration".into());
        };
        let view = store
            .save_verified_github_pat(
                actor,
                VerifiedGitHubPat {
                    owner_id: &owner_id,
                    request_id,
                    secret: &secret,
                    actor_id: NonZeroU64::new(884).ok_or(StoreError::InvalidInput)?,
                    login: "fixture-user",
                },
                now,
            )
            .await?;
        assert_eq!(
            store
                .prepare_github_pat_registration(actor, request_id, &secret, now)
                .await?
                .saved(),
            Some(view.clone())
        );
        let changed_secret = ExternalSecret::new(b"ghp_another_test_token".to_vec())?;
        assert!(matches!(
            store
                .prepare_github_pat_registration(actor, request_id, &changed_secret, now)
                .await,
            Err(StoreError::Conflict)
        ));
        Ok::<GitHubPatGrant, TestError>(view)
    };
    let grant = register(owner, "github:register.v1").await?;
    let foreign = register(stranger, "github:register.v1").await?;
    assert_eq!(
        store
            .github_pat_grants(owner, None, now)
            .await?
            .items
            .as_slice(),
        std::slice::from_ref(&grant)
    );
    assert!(matches!(
        store.agent_github_pat(stranger, agent, now).await,
        Err(StoreError::NotFound)
    ));
    let select = |grant_id, computer_authentication| GitHubPatChange::Select {
        grant_id,
        computer_authentication,
    };
    assert!(matches!(
        store
            .change_agent_github_pat(
                owner,
                agent,
                "foreign-pat",
                None,
                select(&foreign.id, false),
                now
            )
            .await,
        Err(StoreError::NotFound)
    ));
    let before = store
        .agent_mcp_integrations(owner, agent, None, now)
        .await?
        .items
        .into_iter()
        .map(|item| item.id)
        .collect::<Vec<_>>();
    let intent = GitHubPatSelection {
        grant_id: &grant.id,
        computer_authentication: false,
    };
    let prepared = store
        .prepare_agent_github_pat_selection(owner, agent, "select-pat", None, intent, now)
        .await?;
    let GitHubPatSelectionPreparation::Verify {
        expected_actor,
        secret,
    } = prepared
    else {
        return Err("expected a credential verification".into());
    };
    assert_eq!(expected_actor, grant.actor_id);
    assert_eq!(secret.expose(), b"ghp_fixture_github:register.v1");
    let one = store
        .change_agent_github_pat(
            owner,
            agent,
            "select-pat",
            None,
            select(&grant.id, false),
            now,
        )
        .await?;
    assert_eq!(one.action, AgentIntegrationAction::Create);
    assert!(matches!(
        store.prepare_agent_github_pat_selection(owner, agent, "select-pat", None, intent, now).await?,
        GitHubPatSelectionPreparation::Accepted(receipt) if receipt == one
    ));
    assert_eq!(
        store
            .change_agent_github_pat(
                owner,
                agent,
                "select-pat",
                None,
                select(&grant.id, false),
                now
            )
            .await?,
        one
    );
    assert_eq!(
        store
            .agent_integration_result(owner, agent, "select-pat", now)
            .await?
            .as_ref(),
        Some(&one)
    );
    assert_eq!(
        store
            .agent_mcp_integrations(owner, agent, None, now)
            .await?
            .items
            .into_iter()
            .map(|item| item.id)
            .collect::<Vec<_>>(),
        before
    );
    assert!(matches!(
        store
            .change_agent_integration(
                owner,
                agent,
                "mcp-delete-pat",
                &AgentIntegrationChange::Delete { id: one.id.clone() },
                now
            )
            .await,
        Err(StoreError::NotFound)
    ));
    let two = store
        .change_agent_github_pat(
            owner,
            agent,
            "enable-computer",
            Some("select-pat"),
            GitHubPatChange::SetComputerAuthentication(true),
            now,
        )
        .await?;
    assert_eq!(two.id, one.id);
    assert!(matches!(
        store
            .change_agent_github_pat(
                owner,
                agent,
                "stale-detach",
                Some("select-pat"),
                GitHubPatChange::Disconnect,
                now
            )
            .await,
        Err(StoreError::Conflict)
    ));
    let selection = store.agent_github_pat(owner, agent, now).await?;
    let selected = selection.binding.ok_or("missing binding")?;
    assert!(selected.computer_authentication);
    assert_eq!(selected.grant, grant);
    store
        .change_agent_github_pat(
            owner,
            agent,
            "detach-pat",
            selection.revision.as_deref(),
            GitHubPatChange::Disconnect,
            now,
        )
        .await?;
    let detached = store.agent_github_pat(owner, agent, now).await?;
    assert!(detached.binding.is_none());
    assert_eq!(detached.revision.as_deref(), Some("detach-pat"));
    assert!(matches!(
        store
            .change_agent_github_pat(
                owner,
                agent,
                "stale-before-first-connect",
                None,
                select(&grant.id, false),
                now,
            )
            .await,
        Err(StoreError::Conflict)
    ));
    assert_eq!(
        store.github_pat_grants(owner, None, now).await?.items,
        [grant]
    );
    Ok(())
}

impl GitHubPatRegistration {
    fn saved(self) -> Option<GitHubPatGrant> {
        match self {
            Self::Saved(view) => Some(view),
            Self::Verify { .. } => None,
        }
    }
}

pub(in crate::computers) async fn app_selection_contract(
    store: &Store,
    owner: &SecretDigest,
    stranger: &SecretDigest,
    agent: &str,
    now: i64,
) -> Result<(), TestError> {
    use chapchoo_domain::{GitHubAccess, GitHubPermission, GitHubRepositoryId, GitHubScope};
    use std::collections::BTreeMap;
    let id = |id| NonZeroU64::new(id).ok_or(StoreError::InvalidInput);
    let scope = GitHubScope::new(
        id(1)?,
        vec![GitHubRepositoryId::new(2).ok_or(StoreError::InvalidInput)?],
        BTreeMap::from([(GitHubPermission::Contents, GitHubAccess::Read)]),
    )?;
    let key = ExternalSecret::new(b"synthetic-agent-bot-key".to_vec())?;
    let before = store.agent_github_pat(owner, agent, now).await?;
    let draft = GitHubAppSelection {
        agent_id: agent,
        request_id: "set-agent-bot",
        prior_revision: before.revision.as_deref(),
        installation_id: id(3)?,
        scope: &scope,
        computer_authentication: false,
        source: GitHubAppSource::Bot {
            app_id: id(4)?,
            private_key: &key,
        },
    };
    assert!(matches!(
        store
            .prepare_agent_github_app_selection(stranger, &draft, now)
            .await,
        Err(StoreError::NotFound)
    ));
    assert!(
        store
            .prepare_agent_github_app_selection(owner, &draft, now)
            .await?
            .is_none()
    );
    let verified = VerifiedGitHubAppSelection {
        actor_id: id(9)?,
        login: "example[bot]",
        user_revisions: None,
    };
    let accepted = store
        .save_agent_github_app_selection(owner, &draft, &verified, now, now + 20_000)
        .await?;
    assert_eq!(
        store
            .prepare_agent_github_app_selection(owner, &draft, now)
            .await?,
        Some(accepted)
    );
    let selected = store.agent_github_app(owner, agent, now).await?;
    let Some(bot) = selected.binding else {
        return Err("Missing saved app binding".into());
    };
    assert!(matches!(bot.source,GitHubAppSourceView::Bot {app_id} if app_id == id(4)?));
    assert_eq!(bot.scope, scope);
    assert!(
        store
            .agent_github_pat(owner, agent, now)
            .await?
            .binding
            .is_none()
    );
    let removed = store
        .change_agent_github_pat(
            owner,
            agent,
            "remove-agent-bot",
            selected.revision.as_deref(),
            GitHubPatChange::Disconnect,
            now,
        )
        .await?;
    assert_eq!(removed.id, bot.id);
    assert!(
        store
            .agent_github_app(owner, agent, now)
            .await?
            .binding
            .is_none()
    );
    Ok(())
}
