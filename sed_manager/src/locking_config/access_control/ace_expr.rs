//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use sed_spec::types::AceOperand;

/// An ACE boolean expression from one of the ACE objects of the device.
///
/// This object implements [`EvalAceExpr`], so you can compute its value
/// against a set of authenticated authorities.
///
/// [`EvalAceExpr`]: sed_spec::objects::EvalAceExpr
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AceExpr {
    /// The ACE expression was loaded directly from the device via `Get`.
    Loaded(Vec<AceOperand>),
    /// The ACE expression could not be loaded, so its preconfiguration defaults
    /// are assumed.
    Assumed(Vec<AceOperand>),
    /// The device does not allow changing the ACE expression, so this is its
    /// fixed preconfiguration.
    Fixed(Vec<AceOperand>),
}

impl AceExpr {
    pub fn len(&self) -> usize {
        self.operands().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn is_fixed(&self) -> bool {
        matches!(self, Self::Fixed(_))
    }

    pub fn is_assumed(&self) -> bool {
        matches!(self, Self::Assumed(_))
    }

    pub fn is_loaded(&self) -> bool {
        matches!(self, Self::Loaded(_))
    }

    /// Whether `self` is known to be the same as the `current` expression on
    /// the device, as needed for compare-and-swap.
    ///
    /// Unlike `==`, this is always false when either side is [`Assumed`],
    /// because the actual value on the device is unknown in that case.
    ///
    /// [`Assumed`]: Self::Assumed
    pub fn matches(&self, current: &Self) -> bool {
        !self.is_assumed() && !current.is_assumed() && self == current
    }

    pub fn operands(&self) -> &[AceOperand] {
        match self {
            Self::Loaded(operands) | Self::Assumed(operands) | Self::Fixed(operands) => operands,
        }
    }
}

impl<'a> IntoIterator for &'a AceExpr {
    type Item = &'a AceOperand;

    type IntoIter = std::slice::Iter<'a, AceOperand>;

    fn into_iter(self) -> Self::IntoIter {
        self.operands().iter()
    }
}

impl IntoIterator for AceExpr {
    type Item = AceOperand;

    type IntoIter = std::vec::IntoIter<AceOperand>;

    fn into_iter(self) -> Self::IntoIter {
        Vec::from(self).into_iter()
    }
}

impl From<AceExpr> for Vec<AceOperand> {
    fn from(value: AceExpr) -> Self {
        match value {
            AceExpr::Loaded(operands) | AceExpr::Assumed(operands) | AceExpr::Fixed(operands) => operands,
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::super::test_fixtures::*;
    use super::*;

    #[rstest]
    #[case::same_loaded(loaded(), loaded(), true)]
    #[case::same_fixed(fixed_empty(), fixed_empty(), true)]
    #[case::different(loaded(), loaded_other(), false)]
    #[case::assumed_expected(assumed(), loaded(), false)]
    #[case::assumed_current(loaded(), assumed(), false)]
    #[case::assumed_both(assumed(), assumed(), false)]
    fn expr_matches(#[case] expected: AceExpr, #[case] current: AceExpr, #[case] matches: bool) {
        assert_eq!(expected.matches(&current), matches);
    }
}
