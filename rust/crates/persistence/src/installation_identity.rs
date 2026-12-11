use crate::{Store, StoreError, store::operation};
use diesel::sql_types::Binary;
use diesel_async::RunQueryDsl;

pub(crate) const SELECT_FINGERPRINT: &str =
    "SELECT fingerprint FROM installation_identity WHERE singleton=1";

#[derive(diesel::QueryableByName)]
pub(crate) struct FingerprintRow {
    #[diesel(sql_type = Binary)]
    fingerprint: Vec<u8>,
}

impl FingerprintRow {
    pub(crate) fn value(self) -> Result<[u8; 16], Vec<u8>> {
        self.fingerprint.try_into()
    }
}

impl Store {
    pub async fn installation_fingerprint(&self) -> Result<[u8; 16], StoreError> {
        operation!(self, |connection, dialect| {
            let _ = dialect;
            diesel::sql_query(SELECT_FINGERPRINT)
                .get_result::<FingerprintRow>(connection)
                .await?
                .value()
                .map_err(|_| StoreError::Integrity)
        })
    }
}
