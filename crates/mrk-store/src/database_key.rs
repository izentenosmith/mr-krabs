/// The key a database file is encrypted with. Not implemented yet.
pub struct DatabaseKey(());

impl DatabaseKey {
    pub fn new(_bytes: &[u8]) -> crate::Result<Self> {
        Ok(Self(()))
    }
}
