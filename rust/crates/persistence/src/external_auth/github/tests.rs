use std::num::NonZeroU64;

use super::*;

type TestError = Box<dyn std::error::Error + Send + Sync>;

async fn issue(
    store: &Store,
    owner: &SecretDigest,
    input: NewGitHubDeviceSession<'_>,
    now: i64,
) -> Result<GitHubDeviceSession, TestError> {
    let scope = input.scope;
    let registration_id = input.registration_id;
    let replay = NewGitHubDeviceSession {
        scope,
        registration_id,
        request_id: input.request_id,
        reauthorize_grant_id: input.reauthorize_grant_id,
    };
    let GitHubDeviceStartAdmission::Issue { session_id, .. } =
        store.admit_github_device_start(owner, input, now).await?
    else {
        return Err("Missing exclusive issue".into());
    };
    assert!(matches!(
        store.admit_github_device_start(owner, replay, now).await?,
        GitHubDeviceStartAdmission::Observe(GitHubDeviceSession {
            state: GitHubDeviceState::Starting,
            ..
        })
    ));
    Ok(store
        .finish_github_device_start(
            owner,
            GitHubDeviceTarget {
                scope,
                registration_id,
                session_id: &session_id,
                poll_id: None,
            },
            Ok(GitHubIssuedDevice {
                challenge: ExternalSecret::new(b"private-device-proof".to_vec())?,
                expires_at: now + 90_000,
                interval_ms: 1_000,
            }),
            now,
        )
        .await?)
}

pub(crate) async fn device_contract(
    store: &Store,
    owner: &SecretDigest,
    refresh_requester: &SecretDigest,
    other: &SecretDigest,
    other_email: &chapchoo_domain::EmailAddress,
    team_id: &str,
    now: i64,
) -> Result<(), TestError> {
    let scope = AuthenticationScope::Team {
        team_id: team_id.to_owned(),
    };
    let secret = ExternalSecret::new(b"app-client-secret-fixture".to_vec())?;
    let app_draft = GitHubAppChange {
        scope: &scope,
        request_id: "github-app-registration",
        name: "Fixture GitHub App",
        client_id: "Iv1.fixture",
        client_secret: &secret,
        replace: None,
    };
    let app = store.save_github_app(owner, app_draft, now).await?;
    assert!(matches!(
        store.github_apps(other, &scope, None, now).await,
        Err(StoreError::NotFound)
    ));
    let start = |request_id, reauthorize_grant_id| NewGitHubDeviceSession {
        scope: &scope,
        registration_id: &app.id,
        request_id,
        reauthorize_grant_id,
    };
    let overdue = now.saturating_sub(16_000);
    let GitHubDeviceStartAdmission::Issue { session_id, .. } = store
        .admit_github_device_start(owner, start("overdue-device", None), overdue)
        .await?
    else {
        return Err("Expected an original device claim".into());
    };
    let expired = store
        .finish_github_device_start(
            owner,
            GitHubDeviceTarget {
                scope: &scope,
                registration_id: &app.id,
                session_id: &session_id,
                poll_id: None,
            },
            Ok(GitHubIssuedDevice {
                challenge: ExternalSecret::new(b"stale-device-fixture".to_vec())?,
                expires_at: now + 80_000,
                interval_ms: 1_000,
            }),
            overdue + 100,
        )
        .await?;
    assert!(matches!(
        expired.state,
        GitHubDeviceState::Failed(GitHubDeviceFailure::MissingResult)
    ));
    // Separate advancing fixture time from the deliberately backdated check.
    let now = now + 60_000;
    let first = issue(store, owner, start("first-github-device", None), now).await?;
    let GitHubDeviceState::Pending {
        next_poll_at: due, ..
    } = first.state
    else {
        return Err("Expected the first device code".into());
    };
    let target = GitHubDeviceTarget {
        scope: &scope,
        registration_id: &app.id,
        session_id: &first.id,
        poll_id: None,
    };
    assert!(matches!(
        store
            .admit_github_device_poll(other, &scope, &app.id, &first.id, now + 2_000)
            .await,
        Err(StoreError::NotFound)
    ));
    assert!(matches!(
        store
            .admit_github_device_poll(owner, &scope, &app.id, &first.id, due - 1)
            .await?,
        GitHubDeviceAdmission::Observe(GitHubDeviceSession {
            state: GitHubDeviceState::Pending { .. },
            ..
        })
    ));
    assert!(matches!(
        store
            .github_device_status(owner, &scope, &app.id, &first.id, due)
            .await?
            .state,
        GitHubDeviceState::Pending { .. }
    ));
    let (one, two) = tokio::try_join!(
        store.admit_github_device_poll(owner, &scope, &app.id, &first.id, due),
        store.admit_github_device_poll(owner, &scope, &app.id, &first.id, due),
    )?;
    let (one, two) = match (one, two) {
        (one @ GitHubDeviceAdmission::Poll { .. }, two)
        | (two, one @ GitHubDeviceAdmission::Poll { .. }) => (one, two),
        _ => return Err("Missing exclusive poll".into()),
    };
    assert!(matches!(
        two,
        GitHubDeviceAdmission::Observe(GitHubDeviceSession {
            state: GitHubDeviceState::Polling,
            ..
        })
    ));
    let GitHubDeviceAdmission::Poll { poll_id, .. } = one else {
        return Err("Missing poll step".into());
    };
    let verified = |id| -> Result<GitHubDeviceUpdate, TestError> {
        Ok(GitHubDeviceUpdate::Authorized(VerifiedGitHubUser {
            actor_id: NonZeroU64::new(id).ok_or(StoreError::InvalidInput)?,
            login: "fixture-user".to_owned(),
            token_bundle: ExternalSecret::new(b"fixture-grant".to_vec())?,
            expires_at: Some(now + 180_000),
        }))
    };
    let complete = store
        .finish_github_device(
            owner,
            GitHubDeviceTarget {
                poll_id: Some(&poll_id),
                ..target
            },
            verified(936)?,
            now + 1_100,
        )
        .await?;
    let GitHubDeviceState::Succeeded { grant_id } = complete.state else {
        return Err("Missing saved user grant".into());
    };
    assert!(matches!(
        store
            .admit_github_device_start(
                owner,
                start("first-github-device", Some(&grant_id)),
                now + 1_200
            )
            .await,
        Err(StoreError::Conflict)
    ));
    let second = issue(
        store,
        owner,
        start("reauth-github-device", Some(&grant_id)),
        now + 2_000,
    )
    .await?;
    let GitHubDeviceAdmission::Poll { poll_id, .. } = store
        .admit_github_device_poll(owner, &scope, &app.id, &second.id, now + 3_000)
        .await?
    else {
        return Err("Missing second poll".into());
    };
    let invalid_account = store
        .finish_github_device(
            owner,
            GitHubDeviceTarget {
                session_id: &second.id,
                poll_id: Some(&poll_id),
                ..target
            },
            verified(937)?,
            now + 3_100,
        )
        .await?;
    assert!(matches!(
        invalid_account.state,
        GitHubDeviceState::Failed(GitHubDeviceFailure::Access)
    ));

    let stale = issue(
        store,
        owner,
        start("stale-github-device", None),
        now + 4_000,
    )
    .await?;
    let updated = store
        .save_github_app(
            owner,
            GitHubAppChange {
                scope: &scope,
                request_id: "replace-app-credentials",
                name: "Updated GitHub App",
                client_id: &app.client_id,
                client_secret: &secret,
                replace: Some(GitHubAppReplacement {
                    id: &app.id,
                    revision: &app.revision,
                }),
            },
            now + 4_100,
        )
        .await?;
    assert_ne!(app.revision, updated.revision);
    let replay = store
        .save_github_app(
            owner,
            GitHubAppChange {
                scope: &scope,
                request_id: "github-app-registration",
                name: "Fixture GitHub App",
                client_id: "Iv1.fixture",
                client_secret: &secret,
                replace: None,
            },
            now + 4_200,
        )
        .await?;
    assert_eq!(replay, app);
    assert!(matches!(
        store
            .admit_github_device_poll(owner, &scope, &app.id, &stale.id, now + 5_100)
            .await?,
        GitHubDeviceAdmission::Observe(GitHubDeviceSession {
            state: GitHubDeviceState::Failed(GitHubDeviceFailure::Superseded),
            ..
        })
    ));
    let grant_target = GitHubGrantTarget {
        scope: &scope,
        registration_id: &app.id,
        grant_id: &grant_id,
    };
    assert!(matches!(
        store
            .admit_github_user_credential(owner.into(), grant_target, now + 20_000, i64::MAX)
            .await?,
        GitHubUserCredentialAdmission::Current(_)
    ));
    let join = crate::InviteMember {
        team_id: team_id.to_owned(),
        recipient: other_email.clone(),
        signup: None,
    };
    let invitation = store.invite_member(owner, &join, now + 21_000).await?;
    store
        .process_invitation(other, &invitation.invitation.id, true, now + 21_001)
        .await?;
    assert_eq!(
        store
            .github_apps(other, &scope, None, now + 21_002)
            .await?
            .items
            .len(),
        1
    );
    assert!(
        store
            .github_app_grants(other, &scope, &app.id, None, now + 21_002)
            .await?
            .items
            .is_empty()
    );
    assert!(matches!(
        store
            .admit_github_device_poll(other, &scope, &app.id, &first.id, now + 21_002)
            .await,
        Err(StoreError::NotFound)
    ));
    let member_device = issue(store, other, start("member-device", None), now + 22_000).await?;
    let GitHubDeviceAdmission::Poll { poll_id, .. } = store
        .admit_github_device_poll(other, &scope, &app.id, &member_device.id, now + 23_000)
        .await?
    else {
        return Err("Missing member poll".into());
    };
    assert!(matches!(
        store
            .finish_github_device(
                other,
                GitHubDeviceTarget {
                    session_id: &member_device.id,
                    poll_id: Some(&poll_id),
                    ..target
                },
                verified(938)?,
                now + 23_100,
            )
            .await?
            .state,
        GitHubDeviceState::Succeeded { .. }
    ));
    store.leave_team(other, team_id, now + 23_200).await?;
    let invitation = store.invite_member(owner, &join, now + 23_300).await?;
    store
        .process_invitation(other, &invitation.invitation.id, true, now + 23_301)
        .await?;
    assert!(
        store
            .github_app_grants(other, &scope, &app.id, None, now + 23_302)
            .await?
            .items
            .is_empty()
    );
    store.leave_team(other, team_id, now + 23_400).await?;
    assert!(matches!(
        store
            .admit_github_user_credential(owner.into(), grant_target, now + 170_000, now + 170_000)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    let abandoned = now + 173_000;
    let GitHubUserCredentialAdmission::Rotate { step, .. } = store
        .admit_github_user_credential(owner.into(), grant_target, abandoned, abandoned + 500)
        .await?
    else {
        return Err("Expected a refresh claim before dispatch".into());
    };
    assert_eq!(step.until, abandoned + 500);
    assert!(
        !store
            .finish_github_user_rotation(&step, GitHubRotationUpdate::NotDispatched, abandoned + 1,)
            .await?
    );
    assert!(
        !store
            .start_github_user_rotation(owner.into(), grant_target, &step, abandoned + 2)
            .await?
    );
    let renewal = now + 174_000;
    let (one, two) = tokio::try_join!(
        store.admit_github_user_credential(
            refresh_requester.into(),
            grant_target,
            renewal,
            i64::MAX
        ),
        store.admit_github_user_credential(
            refresh_requester.into(),
            grant_target,
            renewal,
            i64::MAX
        ),
    )?;
    let (step, original_revision) = match (one, two) {
        (
            GitHubUserCredentialAdmission::Rotate { step, grant },
            GitHubUserCredentialAdmission::AwaitRotation { until },
        )
        | (
            GitHubUserCredentialAdmission::AwaitRotation { until },
            GitHubUserCredentialAdmission::Rotate { step, grant },
        ) => {
            assert_eq!(step.until, until);
            (step, grant.revision)
        }
        _ => return Err("Expected one rotation owner and one observer".into()),
    };
    assert!(
        store
            .start_github_user_rotation(refresh_requester.into(), grant_target, &step, renewal + 1)
            .await?
    );
    store
        .logout_session(refresh_requester, renewal + 10)
        .await?;
    assert!(matches!(
        store
            .admit_github_user_credential(
                refresh_requester.into(),
                grant_target,
                renewal + 11,
                i64::MAX
            )
            .await,
        Err(StoreError::Unauthenticated)
    ));
    let renewed = VerifiedGitHubUser {
        actor_id: NonZeroU64::new(936).ok_or(StoreError::InvalidInput)?,
        login: "fixture-user".to_owned(),
        token_bundle: ExternalSecret::new(b"rotated-fixture-grant".to_vec())?,
        expires_at: Some(now + 240_000),
    };
    assert!(
        store
            .finish_github_user_rotation(
                &step,
                GitHubRotationUpdate::Authorized(renewed),
                renewal + 100
            )
            .await?
    );
    assert!(matches!(
        store.admit_github_user_credential(owner.into(), grant_target, renewal+101, i64::MAX).await?,
        GitHubUserCredentialAdmission::Current(grant) if grant.revision != original_revision &&
            grant.bundle.expose() == b"rotated-fixture-grant"
    ));
    let GitHubUserCredentialAdmission::Rotate { step, .. } = store
        .admit_github_user_credential(owner.into(), grant_target, now + 235_000, i64::MAX)
        .await?
    else {
        return Err("Expected one subsequent rotation".into());
    };
    assert!(
        store
            .start_github_user_rotation(owner.into(), grant_target, &step, now + 235_001)
            .await?
    );
    assert!(matches!(
        store
            .admit_github_user_credential(owner.into(), grant_target, step.until + 1, i64::MAX)
            .await?,
        GitHubUserCredentialAdmission::SignInRequired
    ));
    assert!(
        !store
            .finish_github_user_rotation(&step, GitHubRotationUpdate::Failed, step.until + 2)
            .await?
    );
    let listed = store
        .github_app_grants(owner, &scope, &app.id, None, step.until + 2)
        .await?;
    assert!(
        matches!(listed.items.as_slice(), [grant] if grant.id==grant_id && grant.sign_in_required)
    );
    let withdrawal = || GitHubAppWithdrawal {
        scope: &scope,
        registration_id: &app.id,
        request_id: "withdraw-github-app",
        prior_revision: &updated.revision,
    };
    assert!(matches!(
        store
            .withdraw_github_app(other, withdrawal(), step.until + 3)
            .await,
        Err(StoreError::NotFound)
    ));
    store
        .withdraw_github_app(owner, withdrawal(), step.until + 3)
        .await?;
    store
        .withdraw_github_app(owner, withdrawal(), step.until + 4)
        .await?;
    assert!(
        store
            .github_apps(owner, &scope, None, step.until + 5)
            .await?
            .items
            .is_empty()
    );
    assert!(matches!(
        store
            .github_app_grants(owner, &scope, &app.id, None, step.until + 6)
            .await,
        Err(StoreError::NotFound)
    ));
    Ok(())
}
