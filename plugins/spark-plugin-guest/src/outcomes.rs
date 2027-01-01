use crate::ActionOutcome;

fn outcome(
    close_launcher: bool,
    toast: Option<String>,
    copy_text: Option<String>,
    open_url: Option<String>,
    replace_query: Option<String>,
    refresh_results: bool,
) -> ActionOutcome {
    ActionOutcome {
        close_launcher,
        toast,
        copy_text,
        open_url,
        replace_query,
        refresh_results,
    }
}

pub fn outcome_toast(message: impl Into<String>) -> ActionOutcome {
    outcome(false, Some(message.into()), None, None, None, false)
}

pub fn outcome_copy(text: impl Into<String>) -> ActionOutcome {
    outcome(
        false,
        Some("Copied".to_owned()),
        Some(text.into()),
        None,
        None,
        false,
    )
}

pub fn outcome_replace(query: impl Into<String>) -> ActionOutcome {
    outcome(false, None, None, None, Some(query.into()), false)
}

pub fn outcome_refresh() -> ActionOutcome {
    outcome(false, None, None, None, None, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outcomes_only_set_their_own_field() {
        let toast = outcome_toast("Saved");
        assert_eq!(toast.toast.as_deref(), Some("Saved"));
        assert!(!toast.close_launcher);
        assert!(!toast.refresh_results);
        assert!(toast.copy_text.is_none());

        let copy = outcome_copy("abc");
        assert_eq!(copy.copy_text.as_deref(), Some("abc"));
        assert_eq!(copy.toast.as_deref(), Some("Copied"));
        assert!(copy.replace_query.is_none());

        let replaced = outcome_replace("gh rust");
        assert_eq!(replaced.replace_query.as_deref(), Some("gh rust"));
        assert!(!replaced.refresh_results);

        let refresh = outcome_refresh();
        assert!(refresh.refresh_results);
        assert!(refresh.toast.is_none());
        assert!(refresh.replace_query.is_none());
    }
}
