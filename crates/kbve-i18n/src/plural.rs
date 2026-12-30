/// A CLDR cardinal plural category: which form of a sentence a count takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Plural {
    /// Arabic's and Welsh's nought.
    Zero,
    /// One, or whatever a locale counts with it (Hindi's 0, Portuguese's 0).
    One,
    /// A dual.
    Two,
    /// A paucal.
    Few,
    /// Large or fractional counts, where a language marks them.
    Many,
    /// Every count no other category takes. Every language has it.
    Other,
}

impl Plural {
    /// Every category, in CLDR order.
    pub const ALL: [Plural; 6] = [
        Plural::Zero,
        Plural::One,
        Plural::Two,
        Plural::Few,
        Plural::Many,
        Plural::Other,
    ];

    /// The key suffix that holds this form: `matches_one`.
    pub fn suffix(self) -> &'static str {
        match self {
            Plural::Zero => "_zero",
            Plural::One => "_one",
            Plural::Two => "_two",
            Plural::Few => "_few",
            Plural::Many => "_many",
            Plural::Other => "_other",
        }
    }

    /// The category `locale` puts the whole number `n` in. Only integer
    /// counts are asked for, so the CLDR operands `v`, `f` and `e` are all 0.
    /// A locale with no rules here gets [`Plural::Other`], which every
    /// catalog family has.
    pub fn of(locale: &str, n: u64) -> Plural {
        let tag = locale.to_ascii_lowercase().replace('_', "-");
        let language = tag.split('-').next().unwrap_or_default();
        let millions = n != 0 && n.is_multiple_of(1_000_000);
        match language {
            "en" => match n {
                1 => Plural::One,
                _ => Plural::Other,
            },
            "es" => match n {
                1 => Plural::One,
                _ if millions => Plural::Many,
                _ => Plural::Other,
            },
            // European Portuguese counts nought as plural; CLDR's `pt` is Brazil's.
            "pt" if tag == "pt-pt" => match n {
                1 => Plural::One,
                _ if millions => Plural::Many,
                _ => Plural::Other,
            },
            "pt" => match n {
                0 | 1 => Plural::One,
                _ if millions => Plural::Many,
                _ => Plural::Other,
            },
            "hi" => match n {
                0 | 1 => Plural::One,
                _ => Plural::Other,
            },
            _ => Plural::Other,
        }
    }

    /// `key` split into its family and form, if it ends in a plural suffix.
    pub fn split(key: &str) -> Option<(&str, Plural)> {
        Plural::ALL.into_iter().find_map(|form| {
            key.strip_suffix(form.suffix())
                .filter(|base| !base.is_empty() && !base.ends_with('.'))
                .map(|base| (base, form))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn forms(locale: &str, counts: &[u64]) -> Vec<Plural> {
        counts.iter().map(|n| Plural::of(locale, *n)).collect()
    }

    #[test]
    fn english_has_one_and_other() {
        use Plural::*;
        assert_eq!(
            forms("en", &[0, 1, 2, 11, 1_000_000]),
            [Other, One, Other, Other, Other]
        );
        assert_eq!(Plural::of("en-GB", 1), One);
    }

    #[test]
    fn spanish_marks_round_millions() {
        use Plural::*;
        assert_eq!(
            forms("es", &[0, 1, 2, 1_000_000, 2_000_000, 1_000_001]),
            [Other, One, Other, Many, Many, Other]
        );
    }

    #[test]
    fn brazilian_portuguese_counts_nought_as_one_and_european_does_not() {
        use Plural::*;
        assert_eq!(forms("pt", &[0, 1, 2, 1_000_000]), [One, One, Other, Many]);
        assert_eq!(forms("pt-BR", &[0, 1]), [One, One]);
        assert_eq!(
            forms("pt_PT", &[0, 1, 2, 3_000_000]),
            [Other, One, Other, Many]
        );
    }

    #[test]
    fn hindi_counts_nought_as_one() {
        use Plural::*;
        assert_eq!(forms("hi", &[0, 1, 2, 1_000_000]), [One, One, Other, Other]);
    }

    #[test]
    fn japanese_and_unknown_locales_have_only_other() {
        use Plural::*;
        assert_eq!(forms("ja", &[0, 1, 2]), [Other, Other, Other]);
        assert_eq!(forms("tlh", &[1]), [Other]);
        assert_eq!(forms("", &[1]), [Other]);
    }

    #[test]
    fn a_key_splits_into_family_and_form() {
        assert_eq!(
            Plural::split("bag.matches_one"),
            Some(("bag.matches", Plural::One))
        );
        assert_eq!(
            Plural::split("matches_other"),
            Some(("matches", Plural::Other))
        );
        assert_eq!(Plural::split("bag.matches"), None);
        assert_eq!(Plural::split("bag._other"), None);
    }
}
