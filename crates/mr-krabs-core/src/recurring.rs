//! Recurring rules, occurrences and detection (DEC-102 Q6, DEC-103 Q7–Q8). Contract stubs
//! (REQ-35) until R1 lands.

use crate::api::{
    OccurrenceDto, OccurrenceRef, RecurringDetectQuery, RecurringDismissInput, RecurringLinkInput,
    RecurringPostInput, RecurringRuleDto, RecurringRuleInput, RecurringSuggestionDto, TxDetailDto,
    TxRowDto,
};
use crate::support::command;
use crate::{ApiError, App};

/// A catalogued recurring command whose slice (R1) has not landed.
fn stub<T>(name: &'static str) -> Result<T, ApiError> {
    command(name, || Err(ApiError::not_implemented(name)))
}

impl App {
    pub fn recurring_list(&self) -> Result<Vec<RecurringRuleDto>, ApiError> {
        stub("recurring_list")
    }

    pub fn recurring_upsert(
        &mut self,
        _input: RecurringRuleInput,
    ) -> Result<RecurringRuleDto, ApiError> {
        stub("recurring_upsert")
    }

    pub fn recurring_delete(&mut self, _id: String) -> Result<(), ApiError> {
        stub("recurring_delete")
    }

    pub fn recurring_post(&mut self, _input: RecurringPostInput) -> Result<TxDetailDto, ApiError> {
        stub("recurring_post")
    }

    pub fn recurring_skip(&mut self, _input: OccurrenceRef) -> Result<RecurringRuleDto, ApiError> {
        stub("recurring_skip")
    }

    pub fn recurring_link(&mut self, _input: RecurringLinkInput) -> Result<TxDetailDto, ApiError> {
        stub("recurring_link")
    }

    pub fn recurring_candidates(&self, _input: OccurrenceRef) -> Result<Vec<TxRowDto>, ApiError> {
        stub("recurring_candidates")
    }

    pub fn recurring_since_last_run(&self) -> Result<Vec<OccurrenceDto>, ApiError> {
        stub("recurring_since_last_run")
    }

    pub fn recurring_detect(
        &self,
        _query: RecurringDetectQuery,
    ) -> Result<Vec<RecurringSuggestionDto>, ApiError> {
        stub("recurring_detect")
    }

    pub fn recurring_dismiss(&mut self, _input: RecurringDismissInput) -> Result<(), ApiError> {
        stub("recurring_dismiss")
    }
}
