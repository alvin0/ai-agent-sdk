//! The columns of one team update, and the order in which the host delivers them.
use super::{JsonTeamSessions, ManagedFault, MemberId, WireFault};
use serde::Serialize;
use std::mem::take;

/// Name the columns with content, in the given order.
pub(in crate::run_engine::session::team_sessions) fn present<const N: usize>(
    columns: [(&'static str, bool); N],
) -> Vec<&'static str> {
    columns
        .into_iter()
        .filter_map(|(name, filled)| filled.then_some(name))
        .collect()
}

fn write<T: Serialize + ?Sized>(output: &mut String, name: &str, value: &T) -> Result<(), WireFault> {
    output.push_str(",\"");
    output.push_str(name);
    output.push_str("\":");
    output.push_str(&serde_json::to_string(value).map_err(WireFault::Output)?);
    Ok(())
}

fn rows<T: Serialize>(output: &mut String, name: &str, rows: &[T]) -> Result<bool, WireFault> {
    if rows.is_empty() {
        return Ok(false);
    }
    write(output, name, rows).map(|()| true)
}

impl JsonTeamSessions {
    /// New members exist before a reply names them. Every reply arrives before
    /// a mail or a member that is ready starts more work.
    pub(super) fn write_update(
        &mut self,
        output: &mut String,
        ready: &[MemberId],
        [members, woken]: [bool; 2],
    ) -> Result<(), ManagedFault> {
        let state = &mut self.0;
        write(output, "ready", ready)?;
        let admissions = rows(output, "admissions", &take(&mut state.admissions))?;
        let redirects = rows(output, "redirects", &take(&mut state.redirects))?;
        let mut wake = rows(output, "activations", &take(&mut state.activations))?;
        wake |= rows(output, "prepareSetups", &take(&mut state.prepare_setups))?;
        wake |= rows(output, "cancelSetups", &take(&mut state.setup_cancels))?;
        wake |= rows(output, "removed", &take(&mut state.removed))?;
        let wake_lead = take(&mut state.wake_lead);
        let (mut progress, mut timeline, mut mail) = (false, false, false);
        if let Some(managed) = &mut state.managed {
            wake |= rows(output, "wakeTimers", &managed.take_timers())?;
            if let Some(actions) = managed.take_progress()? {
                write(output, "progress", &actions)?;
                progress = true;
            }
            if let Some(events) = managed.take_timeline()? {
                write(output, "timeline", &events)?;
                timeline = true;
            }
            mail = managed.publish_mail(output)?;
        } else if let Some((id, lead)) = &mut state.detached_lead
            && let Some(events) = lead.publish(id).map_err(WireFault::Output)?
        {
            output.push_str(",\"timeline\":");
            output.push_str(&events);
            timeline = true;
        }
        if wake_lead {
            write(output, if mail { "wakeAfterMail" } else { "wakeLead" }, &true)?;
        }
        let order = present([
            ("admissions", admissions),
            ("timeline", timeline),
            ("progress", progress),
            ("members", members),
            ("woken", woken),
            ("redirects", redirects),
            ("wake", wake || mail || wake_lead),
            ("ready", !ready.is_empty()),
        ]);
        write(output, "order", &order)?;
        output.push('}');
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::present;

    #[test]
    fn an_update_names_only_the_columns_with_content() {
        assert_eq!(present([("a", true), ("b", false), ("c", true)]), ["a", "c"]);
        assert!(present([("a", false)]).is_empty());
    }
}
