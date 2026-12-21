//! M3 members, friends and split preview (DEC-200 Q1/Q3, DEC-201 Q5). Contract stubs (REQ-200):
//! each answers `NOT_IMPLEMENTED` before reading anything until K1 builds it.

use crate::api::{
    MemberDto, MemberInput, MemberUpdateInput, ParticipantDto, ParticipantRenameInput,
    SplitPreviewDto, SplitPreviewInput,
};
use crate::support::command;
use crate::{ApiError, App};

impl App {
    pub fn member_add(&mut self, _input: MemberInput) -> Result<MemberDto, ApiError> {
        command("member_add", || {
            Err(ApiError::not_implemented("member_add"))
        })
    }

    pub fn member_update(&mut self, _input: MemberUpdateInput) -> Result<MemberDto, ApiError> {
        command("member_update", || {
            Err(ApiError::not_implemented("member_update"))
        })
    }

    pub fn split_preview(&self, _input: SplitPreviewInput) -> Result<SplitPreviewDto, ApiError> {
        command("split_preview", || {
            Err(ApiError::not_implemented("split_preview"))
        })
    }

    pub fn participant_list(&self) -> Result<Vec<ParticipantDto>, ApiError> {
        command("participant_list", || {
            Err(ApiError::not_implemented("participant_list"))
        })
    }

    pub fn participant_rename(
        &mut self,
        _input: ParticipantRenameInput,
    ) -> Result<ParticipantDto, ApiError> {
        command("participant_rename", || {
            Err(ApiError::not_implemented("participant_rename"))
        })
    }
}
