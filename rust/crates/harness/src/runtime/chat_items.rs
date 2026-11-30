//! Bounded root-turn display correlation, independent of physical work tracking.
use chapchoo_domain::NativeChatActivity;
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct ChatItems {
    seen: BTreeSet<String>,
    active: Vec<(String, NativeChatActivity)>,
    uncertain: bool,
}

impl ChatItems {
    pub(super) fn start(&mut self, id: &str, activity: NativeChatActivity) {
        if self.remember(id) {
            self.active.push((id.to_owned(), activity));
        }
    }

    pub(super) fn finish(&mut self, id: &str) {
        self.active.retain(|(key, _)| key != id);
        self.remember(id);
    }

    fn remember(&mut self, id: &str) -> bool {
        if self.uncertain || id.is_empty() || id.len() > 128 || self.seen.contains(id) {
            return false;
        }
        if self.seen.len() >= 4_096 {
            self.uncertain = true;
            self.active.clear();
            return false;
        }
        self.seen.insert(id.to_owned())
    }

    pub(super) fn current(&self) -> NativeChatActivity {
        self.active
            .last()
            .map_or(NativeChatActivity::Thinking, |(_, kind)| kind.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use NativeChatActivity as A;

    #[test]
    fn picks_latest_distinct_active_start_never_a_completed_call() {
        let mut items = ChatItems::default();
        items.finish("old");
        items.start("old", A::Computer);
        assert_eq!(items.current(), A::Thinking);
        items.start("one", A::OtherBuiltin);
        items.start("two", A::Writing);
        items.start("one", A::Computer);
        assert_eq!(items.current(), A::Writing);
        items.finish("two");
        assert_eq!(items.current(), A::OtherBuiltin);
        items.finish("one");
        assert_eq!(items.current(), A::Thinking);
    }
}
