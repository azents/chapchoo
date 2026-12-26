//! Calendar calculations for already accepted Agent task schedules.

use serde::{Deserialize, Serialize};

use jiff::{
    Timestamp, ToSpan,
    civil::{Date, DateTime, Weekday},
    tz::TimeZone,
};

/// Prefix of insertion receipts reserved for internal Agent task dispatches.
pub const AGENT_TASK_INSERTION_PREFIX: &str = "task-assignment-";

/// Management tools supplied by the sealed Chapchoo conversation capability.
pub const AGENT_TASK_MANAGEMENT_TOOLS: [&str; 6] = [
    "list_tasks",
    "read_task",
    "save_task",
    "change_task",
    "schedule_task",
    "submit_task_results",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskRecurrence {
    Once,
    ElapsedSeconds(u32),
    Daily,
    Weekdays,
    Weekly,
    Monthly,
    LastDayOfMonth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalTimeResolution {
    RequireUnambiguous,
    Earlier,
    Later,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InvalidTaskSchedule {
    #[error("The schedule date or time zone is invalid")]
    Invalid,
    #[error("The schedule's local time requires a time zone transition policy")]
    Ambiguous,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskOccurrenceWindow {
    pub latest_due_at_ms: Option<i64>,
    pub next_at_ms: Option<i64>,
    pub unresolved_local_time: bool,
}

#[derive(Debug, Clone)]
pub struct TaskScheduleTime {
    first_at: Timestamp,
    zone: TimeZone,
    recurrence: TaskRecurrence,
    resolution: LocalTimeResolution,
    end_at: Option<Timestamp>,
}

impl TaskScheduleTime {
    pub fn valid_timestamp(milliseconds: i64) -> bool {
        timestamp(milliseconds).is_ok()
    }

    pub fn new(
        first_at_ms: i64,
        time_zone: &str,
        recurrence: TaskRecurrence,
        resolution: LocalTimeResolution,
        end_at_ms: Option<i64>,
    ) -> Result<Self, InvalidTaskSchedule> {
        if time_zone.is_empty()
            || time_zone.len() > 128
            || recurrence == TaskRecurrence::ElapsedSeconds(0)
        {
            return Err(InvalidTaskSchedule::Invalid);
        }
        let first_at = timestamp(first_at_ms)?;
        let zone = TimeZone::get(time_zone).map_err(|_| InvalidTaskSchedule::Invalid)?;
        if zone.iana_name().is_none() {
            return Err(InvalidTaskSchedule::Invalid);
        }
        let end_at = end_at_ms.map(timestamp).transpose()?;
        if end_at.is_some_and(|end| end < first_at) {
            return Err(InvalidTaskSchedule::Invalid);
        }
        let first_date = first_at.to_zoned(zone.clone()).date();
        if recurrence == TaskRecurrence::Weekdays && !weekday(first_date)
            || recurrence == TaskRecurrence::LastDayOfMonth
                && first_date.day() != first_date.days_in_month()
        {
            return Err(InvalidTaskSchedule::Invalid);
        }
        Ok(Self {
            first_at,
            zone,
            recurrence,
            resolution,
            end_at,
        })
    }

    /// Evaluate the newest eligible due occurrence and the next future one.
    /// The caller's cursor excludes consumed or intentionally paused instants.
    pub fn occurrence_window(
        &self,
        cursor_at_ms: i64,
        now_ms: i64,
    ) -> Result<TaskOccurrenceWindow, InvalidTaskSchedule> {
        let cursor = timestamp(cursor_at_ms)?.max(self.first_at);
        let now = timestamp(now_ms)?;
        let search_until = self.end_at.map_or(now, |end| end.min(now));
        let mut unresolved_local_time = false;
        let (latest_due, next) = {
            let mut resolve = |result| match result {
                Ok(value) => Ok(value),
                Err(InvalidTaskSchedule::Ambiguous) => {
                    unresolved_local_time = true;
                    Ok(None)
                }
                Err(error) => Err(error),
            };
            let latest_due = if search_until < cursor {
                None
            } else {
                resolve(self.occurrence(search_until, true))?.filter(|&due| due >= cursor)
            };
            let forward_after = if cursor > now {
                timestamp(cursor.as_millisecond() - 1)?
            } else {
                now
            };
            let next = resolve(self.occurrence(forward_after, false))?;
            (latest_due, next)
        };
        Ok(TaskOccurrenceWindow {
            latest_due_at_ms: latest_due.map(|time| time.as_millisecond()),
            next_at_ms: next
                .filter(|&next| self.end_at.is_none_or(|end| next <= end))
                .map(|time| time.as_millisecond()),
            unresolved_local_time,
        })
    }

    fn occurrence(
        &self,
        pivot: Timestamp,
        reverse: bool,
    ) -> Result<Option<Timestamp>, InvalidTaskSchedule> {
        if pivot < self.first_at {
            return Ok((!reverse).then_some(self.first_at));
        }
        if !reverse && self.end_at.is_some_and(|end| end <= pivot) {
            return Ok(None);
        }
        match self.recurrence {
            TaskRecurrence::Once => Ok(reverse.then_some(self.first_at)),
            TaskRecurrence::ElapsedSeconds(seconds) => {
                let first = self.first_at.as_millisecond();
                let interval = i64::from(seconds) * 1000;
                let periods = (pivot.as_millisecond() - first) / interval + i64::from(!reverse);
                timestamp(first + periods * interval).map(Some)
            }
            _ => self.calendar_occurrence(pivot, reverse),
        }
    }

    fn calendar_occurrence(
        &self,
        pivot: Timestamp,
        reverse: bool,
    ) -> Result<Option<Timestamp>, InvalidTaskSchedule> {
        let anchor = self.first_at.to_zoned(self.zone.clone()).datetime();
        let pivot_local = self.zone.to_datetime(pivot);
        let step = if reverse { -1 } else { 1 };
        let mut date = pivot_local.date();

        loop {
            if date < anchor.date() {
                return Ok(None);
            }
            if self.calendar_day(anchor.date(), date) {
                let local = date.to_datetime(anchor.time());
                let earliest = self
                    .zone
                    .to_ambiguous_timestamp(local)
                    .earlier()
                    .map_err(|_| InvalidTaskSchedule::Invalid)?;
                if !reverse && self.end_at.is_some_and(|end| earliest > end) {
                    return Ok(None);
                }
                if date == anchor.date() {
                    if reverse || self.first_at > pivot {
                        return Ok(Some(self.first_at));
                    }
                } else if !reverse || earliest <= pivot {
                    let occurrence = self.resolve(local)?;
                    if (reverse && occurrence <= pivot) || (!reverse && occurrence > pivot) {
                        return Ok(Some(occurrence));
                    }
                }
            }
            date = date
                .checked_add(step.days())
                .map_err(|_| InvalidTaskSchedule::Invalid)?;
        }
    }

    fn resolve(&self, value: DateTime) -> Result<Timestamp, InvalidTaskSchedule> {
        let instant = self.zone.to_ambiguous_timestamp(value);
        match self.resolution {
            LocalTimeResolution::RequireUnambiguous => instant
                .unambiguous()
                .map_err(|_| InvalidTaskSchedule::Ambiguous),
            LocalTimeResolution::Earlier => {
                instant.earlier().map_err(|_| InvalidTaskSchedule::Invalid)
            }
            LocalTimeResolution::Later => instant.later().map_err(|_| InvalidTaskSchedule::Invalid),
        }
    }

    fn calendar_day(&self, anchor: Date, candidate: Date) -> bool {
        match self.recurrence {
            TaskRecurrence::Daily => true,
            TaskRecurrence::Weekdays => weekday(candidate),
            TaskRecurrence::Weekly => candidate.weekday() == anchor.weekday(),
            TaskRecurrence::Monthly => candidate.day() == anchor.day(),
            TaskRecurrence::LastDayOfMonth => candidate.day() == candidate.days_in_month(),
            TaskRecurrence::Once | TaskRecurrence::ElapsedSeconds(_) => false,
        }
    }
}

fn weekday(date: Date) -> bool {
    !matches!(date.weekday(), Weekday::Saturday | Weekday::Sunday)
}

fn timestamp(ms: i64) -> Result<Timestamp, InvalidTaskSchedule> {
    Timestamp::from_millisecond(ms).map_err(|_| InvalidTaskSchedule::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instant(text: &str) -> Result<i64, jiff::Error> {
        Ok(text.parse::<Timestamp>()?.as_millisecond())
    }

    #[test]
    fn finds_only_latest_due_and_keeps_next_weekday() -> Result<(), Box<dyn std::error::Error>> {
        let first = instant("2026-12-21T08:00:00+09:00")?;
        let schedule = TaskScheduleTime::new(
            first,
            "Asia/Seoul",
            TaskRecurrence::Weekdays,
            LocalTimeResolution::RequireUnambiguous,
            None,
        )?;
        let saturday = instant("2026-12-26T19:00:00+09:00")?;
        assert_eq!(
            schedule.occurrence_window(first, saturday)?,
            TaskOccurrenceWindow {
                latest_due_at_ms: Some(instant("2026-12-25T08:00:00+09:00")?),
                next_at_ms: Some(instant("2026-12-28T08:00:00+09:00")?),
                unresolved_local_time: false,
            }
        );
        let resumed = instant("2026-12-28T08:00:00+09:00")?;
        assert_eq!(
            schedule
                .occurrence_window(resumed, saturday)?
                .latest_due_at_ms,
            None
        );
        Ok(())
    }

    #[test]
    fn monthly_anchor_survives_short_month_and_counts_end() -> Result<(), Box<dyn std::error::Error>>
    {
        let first = instant("2026-01-31T09:00:00Z")?;
        let final_at = instant("2026-03-31T09:00:00Z")?;
        let schedule = TaskScheduleTime::new(
            first,
            "UTC",
            TaskRecurrence::Monthly,
            LocalTimeResolution::RequireUnambiguous,
            Some(final_at),
        )?;
        let february = instant("2026-02-28T09:00:00Z")?;
        assert_eq!(
            schedule.occurrence_window(first, february)?.next_at_ms,
            Some(final_at)
        );
        assert_eq!(
            schedule.occurrence_window(first, final_at)?,
            TaskOccurrenceWindow {
                latest_due_at_ms: Some(final_at),
                next_at_ms: None,
                unresolved_local_time: false,
            }
        );
        Ok(())
    }

    #[test]
    fn daily_keeps_local_hour_when_utc_offset_changes() -> Result<(), Box<dyn std::error::Error>> {
        let first = instant("2026-03-07T09:00:00-05:00")?;
        let schedule = TaskScheduleTime::new(
            first,
            "America/New_York",
            TaskRecurrence::Daily,
            LocalTimeResolution::RequireUnambiguous,
            None,
        )?;
        assert_eq!(
            schedule.occurrence_window(first, first)?.next_at_ms,
            Some(instant("2026-03-08T09:00:00-04:00")?)
        );
        Ok(())
    }
    #[test]
    fn repeated_wall_time_uses_the_explicit_resolution() -> Result<(), Box<dyn std::error::Error>> {
        let first = instant("2026-10-31T01:30:00-04:00")?;
        let pivot = instant("2026-11-01T01:15:00-05:00")?;
        let schedule = TaskScheduleTime::new(
            first,
            "America/New_York",
            TaskRecurrence::Daily,
            LocalTimeResolution::Earlier,
            None,
        )?;
        assert_eq!(
            schedule.occurrence_window(first, pivot)?.latest_due_at_ms,
            Some(instant("2026-11-01T01:30:00-04:00")?)
        );
        let schedule = TaskScheduleTime::new(
            first,
            "America/New_York",
            TaskRecurrence::Daily,
            LocalTimeResolution::Later,
            None,
        )?;
        assert_eq!(
            schedule.occurrence_window(first, pivot)?.next_at_ms,
            Some(instant("2026-11-01T01:30:00-05:00")?)
        );
        Ok(())
    }
    #[test]
    fn a_later_unresolved_time_keeps_the_current_valid_occurrence()
    -> Result<(), Box<dyn std::error::Error>> {
        let first = instant("2026-03-07T02:30:00-05:00")?;
        let end = instant("2026-03-07T10:00:00-05:00")?;
        let open = TaskScheduleTime::new(
            first,
            "America/New_York",
            TaskRecurrence::Daily,
            LocalTimeResolution::RequireUnambiguous,
            None,
        )?;
        let bounded = TaskScheduleTime::new(
            first,
            "America/New_York",
            TaskRecurrence::Daily,
            LocalTimeResolution::RequireUnambiguous,
            Some(end),
        )?;
        assert_eq!(
            open.occurrence_window(first, first)?,
            TaskOccurrenceWindow {
                latest_due_at_ms: Some(first),
                next_at_ms: None,
                unresolved_local_time: true,
            }
        );
        assert_eq!(
            bounded.occurrence_window(first, first)?,
            TaskOccurrenceWindow {
                latest_due_at_ms: Some(first),
                next_at_ms: None,
                unresolved_local_time: false,
            }
        );
        Ok(())
    }
    #[test]
    fn recovery_before_a_future_gap_keeps_the_previous_due_day()
    -> Result<(), Box<dyn std::error::Error>> {
        let first = instant("2026-03-07T02:30:00-05:00")?;
        let pivot = instant("2026-03-08T00:15:00-05:00")?;
        let schedule = TaskScheduleTime::new(
            first,
            "America/New_York",
            TaskRecurrence::Daily,
            LocalTimeResolution::RequireUnambiguous,
            None,
        )?;
        assert_eq!(
            schedule.occurrence_window(first, pivot)?.latest_due_at_ms,
            Some(first)
        );
        Ok(())
    }
}
