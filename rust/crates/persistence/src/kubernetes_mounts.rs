//! Pair reports under the Computer lock and compare against the exact pin.

const CLOCK: &str = "WITH observed_at AS (SELECT CAST(? AS BIGINT) AS now_ms)";
const CURRENT: &str = include_str!("compare_kubernetes_mount.sql");

pub(crate) fn compare_sql() -> String {
    format!(
        "{CLOCK}
         INSERT INTO chat_kubernetes_pinned_mounts
           (computer_id, provider_id, pvc_uid, bound_volume, storage_class, ext4_root)
         {CURRENT}
         ON CONFLICT (computer_id) DO UPDATE SET quarantined=TRUE
         WHERE chat_kubernetes_pinned_mounts.quarantined=FALSE AND
           (chat_kubernetes_pinned_mounts.provider_id<>excluded.provider_id
            OR chat_kubernetes_pinned_mounts.pvc_uid<>excluded.pvc_uid
            OR chat_kubernetes_pinned_mounts.bound_volume<>excluded.bound_volume
            OR chat_kubernetes_pinned_mounts.storage_class<>excluded.storage_class
            OR chat_kubernetes_pinned_mounts.ext4_root<>excluded.ext4_root)"
    )
}

pub(crate) const KUBERNETES_ORIGINAL: &str = "linux-ext4-kubernetes-v1";

pub(crate) fn live_witness_sql() -> String {
    format!(
        "{CLOCK}, current_mount(computer_id,provider_id,pvc_uid,bound_volume,storage_class,ext4_root) AS ({CURRENT})
         SELECT current_mount.ext4_root, route.connection_id FROM current_mount
         JOIN connector_connections route ON route.computer_id=current_mount.computer_id
         JOIN chat_kubernetes_pinned_mounts pin
           ON pin.computer_id=current_mount.computer_id AND pin.provider_id=current_mount.provider_id
          AND pin.pvc_uid=current_mount.pvc_uid AND pin.bound_volume=current_mount.bound_volume
          AND pin.storage_class=current_mount.storage_class AND pin.ext4_root=current_mount.ext4_root
         WHERE pin.quarantined=FALSE"
    )
}

#[derive(diesel::QueryableByName)]
pub(crate) struct LiveMountWitness {
    #[diesel(sql_type = diesel::sql_types::Binary)]
    pub(crate) ext4_root: Vec<u8>,
    #[diesel(sql_type = crate::entity_id::IdentitySql)]
    pub(crate) connection_id: crate::entity_id::EntityId,
}

macro_rules! live_kubernetes_mount {
    ($connection:expr, $dialect:expr, $computer:expr) => {{
        let now = $crate::directory::database_now!($connection, $dialect);
        diesel::sql_query($dialect.query(&$crate::kubernetes_mounts::live_witness_sql()))
            .bind::<diesel::sql_types::BigInt, _>(now)
            .bind::<$crate::entity_id::IdentitySql, _>($computer)
            .get_result::<$crate::kubernetes_mounts::LiveMountWitness>($connection)
            .await
            .optional()?
    }};
}

macro_rules! compare_kubernetes_mount {
    ($connection:expr, $dialect:expr, $computer:expr) => {{
        let now = $crate::directory::database_now!($connection, $dialect);
        diesel::sql_query($dialect.query(&$crate::kubernetes_mounts::compare_sql()))
            .bind::<diesel::sql_types::BigInt, _>(now)
            .bind::<$crate::entity_id::IdentitySql, _>($computer)
            .execute($connection)
            .await?;
    }};
}
pub(crate) use compare_kubernetes_mount;
pub(crate) use live_kubernetes_mount;

macro_rules! is_kubernetes_hosted_target {
    ($connection:expr, $dialect:expr, $computer:expr) => {{
        #[derive(diesel::QueryableByName)]
        struct KubernetesTarget {
            #[diesel(sql_type = diesel::sql_types::Bool)]
            kubernetes: bool,
        }
        diesel::sql_query($dialect.query(
            "SELECT EXISTS (SELECT 1 FROM computers c JOIN computer_providers p
                 ON p.id=c.provider_id WHERE c.id=? AND c.kind='CLOUD'
                 AND p.provider_kind='KUBERNETES') AS kubernetes",
        ))
        .bind::<$crate::entity_id::IdentitySql, _>($computer)
        .get_result::<KubernetesTarget>($connection)
        .await?
        .kubernetes
    }};
}
pub(crate) use is_kubernetes_hosted_target;

macro_rules! require_live_hosted_mount {
    ($connection:expr, $dialect:expr, $computer:expr, $route:expr) => {{
        let computer = $computer;
        if $crate::kubernetes_mounts::is_kubernetes_hosted_target!($connection, $dialect, computer)
        {
            let connection_id = $crate::entity_id::EntityId::from_dto(
                $crate::entity_id::EntityKind::Connection,
                $route,
            )?;
            Some(
                $crate::kubernetes_mounts::live_kubernetes_mount!($connection, $dialect, computer)
                    .filter(|proof| proof.connection_id == connection_id)
                    .ok_or($crate::StoreError::InvalidTransition)?,
            )
        } else {
            None
        }
    }};
}
pub(crate) use require_live_hosted_mount;
