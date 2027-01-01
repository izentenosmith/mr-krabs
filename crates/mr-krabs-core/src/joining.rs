//! A new identity for this Mac, and the way in and out of joining a household (docs/05, ADR-0026).

use crate::peers::give_new_id;
use crate::{ApiError, App, ErrorCode};

fn not_built() -> ApiError {
    ApiError::new(ErrorCode::NotImplemented, "not built yet")
}

impl App {
    /// Keeps the data and gives this Mac a new device id: `id`, or one made here. Ends the pairing.
    /// Answers the new id.
    pub fn take_new_identity(&mut self, id: Option<&str>) -> Result<String, ApiError> {
        let id = match id {
            Some(id) => self.unknown_id(id)?,
            None => uuid::Uuid::now_v7().to_string(),
        };
        let given = give_new_id(&mut self.store, &id);
        self.reload_peers();
        given?;
        tracing::info!("a new identity");
        Ok(id)
    }

    /// `id`, if it is a device id as the app writes them and this database doesn't know it.
    fn unknown_id(&self, id: &str) -> Result<String, ApiError> {
        let parsed = uuid::Uuid::parse_str(id).map(|u| u.to_string());
        if parsed.is_ok_and(|u| u == id) {
            if self.store.knows_device(id)? {
                return Err(ApiError::new(ErrorCode::Conflict, "a known device id"));
            }
            return Ok(id.to_owned());
        }
        Err(ApiError::validation("not a device id"))
    }

    /// Puts an empty database with the device id `id` in the place of this one, after an automatic
    /// copy. Answers the copy's file name.
    pub fn replace_with_empty(&mut self, _id: &str) -> Result<String, ApiError> {
        Err(not_built())
    }

    /// The file name of the copy to go back to while this Mac is joining.
    pub fn joining(&self) -> Result<Option<String>, ApiError> {
        Err(not_built())
    }

    /// Cancels the join: the copy it started from comes back whole.
    pub fn put_back(&mut self) -> Result<(), ApiError> {
        Err(not_built())
    }

    /// Forgets a Mac that cancelled its join.
    pub fn forget_peer(&mut self, _id: &str) -> Result<(), ApiError> {
        Err(not_built())
    }
}
