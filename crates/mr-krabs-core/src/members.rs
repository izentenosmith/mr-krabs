//! M3 members, friends and split preview (DEC-200 Q1/Q3, DEC-201 Q5).

use mrk_store::{MemberRow, ParticipantRow};

use crate::FieldReason;
use crate::api::{
    MemberColor, MemberDto, MemberInput, MemberUpdateInput, ParticipantDto, ParticipantRenameInput,
    SplitPreviewDto, SplitPreviewInput,
};
use crate::household::NAME_MAX;
use crate::shares::participant_key;
use crate::support::{Fields, check_id, command, field_error, wire};
use crate::{ApiError, App, ErrorCode};

/// A household has exactly two members (DEC-200 Q1).
pub(crate) const MAX_MEMBERS: usize = 2;

impl App {
    /// Adds the partner while the household has one member, with the colour I don't hold; my
    /// own colour, if never chosen, becomes `member_a` in the same write (X-200 b).
    pub fn member_add(&mut self, input: MemberInput) -> Result<MemberDto, ApiError> {
        command("member_add", || {
            let mut f = Fields::default();
            let name = f.name("displayName", &input.display_name, NAME_MAX);
            f.finish()?;
            let household = self.household_row()?;
            let me = self.me()?;
            let members = self.store.members()?;
            if members.len() >= MAX_MEMBERS {
                return Err(ApiError::new(
                    ErrorCode::Conflict,
                    "the household already has two members",
                ));
            }
            let mine = members
                .iter()
                .find(|m| m.id == me)
                .ok_or_else(|| ApiError::internal("the local member is not a member"))?;
            let held = colour_of(mine, &me);
            if input.color == held {
                return Err(field_error(
                    ErrorCode::Validation,
                    "color",
                    FieldReason::Taken,
                    "the other member holds that colour",
                ));
            }
            let partner = MemberRow {
                id: crate::support::new_id(),
                display_name: name,
                color: Some(wire(input.color)),
            };
            let fill = (mine.color.is_none()).then(|| MemberRow {
                color: Some(wire(held)),
                ..mine.clone()
            });
            self.store.write(|w| {
                if let Some(m) = &fill {
                    w.update_member(m)?;
                }
                w.insert_member(&household.id, &partner)?;
                Ok::<_, ApiError>(())
            })?;
            tracing::debug!(member = %partner.id, "member added");
            Ok(member_dto(&partner, &me))
        })
    }

    /// Renames a member or changes its colour; the colour the other member holds swaps both
    /// in one write (X-200 b).
    pub fn member_update(&mut self, input: MemberUpdateInput) -> Result<MemberDto, ApiError> {
        command("member_update", || {
            let mut f = Fields::default();
            let name = input
                .display_name
                .as_deref()
                .map(|n| f.name("displayName", n, NAME_MAX));
            f.finish()?;
            check_id(&input.id)?;
            let me = self.me()?;
            let members = self.store.members()?;
            let current = members
                .iter()
                .find(|m| m.id == input.id)
                .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "no such member"))?;
            let mut updated = MemberRow {
                display_name: name.unwrap_or_else(|| current.display_name.clone()),
                color: Some(wire(colour_of(current, &me))),
                ..current.clone()
            };
            let mut other = None;
            if let Some(colour) = input.color {
                updated.color = Some(wire(colour));
                if let Some(o) = members.iter().find(|m| m.id != input.id)
                    && colour_of(o, &me) == colour
                {
                    other = Some(MemberRow {
                        color: Some(wire(colour_of(current, &me))),
                        ..o.clone()
                    });
                }
            }
            self.store.write(|w| {
                w.update_member(&updated)?;
                if let Some(o) = &other {
                    w.update_member(o)?;
                }
                Ok::<_, ApiError>(())
            })?;
            tracing::debug!(member = %updated.id, "member updated");
            Ok(member_dto(&updated, &me))
        })
    }

    pub fn split_preview(&self, input: SplitPreviewInput) -> Result<SplitPreviewDto, ApiError> {
        command("split_preview", || self.preview(&input))
    }

    /// Every friend, with whether a live share of a live entry names them (DEC-201 Q5).
    pub fn participant_list(&self) -> Result<Vec<ParticipantDto>, ApiError> {
        command("participant_list", || {
            let shares = self.store.entry_shares()?;
            Ok(self
                .store
                .participants()?
                .into_iter()
                .map(|p| ParticipantDto {
                    in_use: shares
                        .iter()
                        .any(|s| s.participant_id.as_deref() == Some(&p.id)),
                    id: p.id,
                    name: p.name,
                })
                .collect())
        })
    }

    /// Renames a friend; a name another friend has (ignoring case and accents) is `CONFLICT`,
    /// so a friend typed by name always finds one person (Q-household-commands-3 A).
    pub fn participant_rename(
        &mut self,
        input: ParticipantRenameInput,
    ) -> Result<ParticipantDto, ApiError> {
        command("participant_rename", || {
            let mut f = Fields::default();
            let name = f.name("name", &input.name, NAME_MAX);
            f.finish()?;
            check_id(&input.id)?;
            let all = self.store.participants()?;
            let current = all
                .iter()
                .find(|p| p.id == input.id)
                .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "no such participant"))?;
            // The same key a typed friend name resolves by, so a rename can neither clash
            // with another friend nor leave a name with nothing visible (F39).
            let key = participant_key(&name);
            if key.is_empty() {
                return Err(field_error(
                    ErrorCode::Validation,
                    "name",
                    FieldReason::InvalidName,
                    "a participant name is required",
                ));
            }
            if all
                .iter()
                .any(|p| p.id != input.id && participant_key(&p.name) == key)
            {
                return Err(field_error(
                    ErrorCode::Conflict,
                    "name",
                    FieldReason::Taken,
                    "another participant has that name",
                ));
            }
            let row = ParticipantRow {
                name,
                ..current.clone()
            };
            self.store.write(|w| {
                w.update_participant(&row)?;
                Ok::<_, ApiError>(())
            })?;
            let in_use = self
                .store
                .entry_shares()?
                .iter()
                .any(|s| s.participant_id.as_deref() == Some(&row.id));
            Ok(ParticipantDto {
                id: row.id,
                name: row.name,
                in_use,
            })
        })
    }
}

/// A member's colour; one never chosen reads as the token it gets at the first colour write:
/// `member_a` for me, `member_b` for the partner.
fn colour_of(m: &MemberRow, me: &str) -> MemberColor {
    m.color
        .as_deref()
        .and_then(MemberColor::from_stored)
        .unwrap_or(if m.id == me {
            MemberColor::MemberA
        } else {
            MemberColor::MemberB
        })
}

fn member_dto(m: &MemberRow, me: &str) -> MemberDto {
    MemberDto {
        id: m.id.clone(),
        display_name: m.display_name.clone(),
        color: Some(colour_of(m, me)),
    }
}
