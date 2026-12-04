use serde::{Deserialize, Serialize};

use crate::Modifier;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyCombo {
    pub key: String,
    pub modifiers: Vec<Modifier>,
}

impl KeyCombo {
    /// Return or Shift-Return. These are the only keys a headless caller may
    /// post to one background process. Any other modifier stays refused.
    pub fn is_return_or_shift_return(&self) -> bool {
        matches!(self.key.as_str(), "return" | "enter")
            && self.modifiers.len() <= 1
            && self
                .modifiers
                .iter()
                .all(|modifier| *modifier == Modifier::Shift)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn combo(key: &str, modifiers: Vec<Modifier>) -> KeyCombo {
        KeyCombo {
            key: key.into(),
            modifiers,
        }
    }

    #[test]
    fn return_and_shift_return_are_background_text_keys() {
        assert!(combo("return", Vec::new()).is_return_or_shift_return());
        assert!(combo("enter", Vec::new()).is_return_or_shift_return());
        assert!(combo("return", vec![Modifier::Shift]).is_return_or_shift_return());
        assert!(combo("enter", vec![Modifier::Shift]).is_return_or_shift_return());
    }

    #[test]
    fn other_combos_are_not_background_text_keys() {
        assert!(!combo("a", Vec::new()).is_return_or_shift_return());
        assert!(!combo("return", vec![Modifier::Meta]).is_return_or_shift_return());
        assert!(
            !combo("return", vec![Modifier::Shift, Modifier::Meta]).is_return_or_shift_return()
        );
        assert!(!combo("tab", vec![Modifier::Shift]).is_return_or_shift_return());
    }
}
