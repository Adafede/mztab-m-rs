//! Target-indexed CV-mapping rule checking (`X007`–`X009`).

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

use super::terms::term;
use super::uses::Use;
use crate::cv::{self, Logic, Rule, RuleTerm, Target, TermLookup};
use crate::diag::code::Code;
use crate::param::Param;
use crate::validate::report::{Report, Site};

/// How one rule term judges an accession.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Match {
    Yes,
    No,
    Unknown,
}

fn matches(rule_term: &RuleTerm, accession: &str, terms: &dyn TermLookup) -> Match {
    if rule_term.use_term && accession == rule_term.accession {
        Match::Yes
    } else if !rule_term.allow_children {
        Match::No
    } else if !terms.covers(cv::prefix(accession)) {
        Match::Unknown
    } else if terms.is_descendant(accession, rule_term.accession) {
        Match::Yes
    } else {
        Match::No
    }
}

struct RuleUse<'a> {
    site: Site,
    scope: u32,
    accession: &'a str,
}

/// Evaluates all CV-mapping rules against `uses` in canonical rule order,
/// indexing `uses` by `Target` once to avoid scanning empty targets.
pub(super) fn check_all(uses: &[Use<'_>], terms: &dyn TermLookup, report: &mut Report<'_, '_>) {
    let mut by_target: BTreeMap<Target, Vec<RuleUse<'_>>> = BTreeMap::new();
    for u in uses {
        if let (Some((target, scope)), Param::Cv { accession, .. }) = (u.slot, u.param.as_ref()) {
            by_target.entry(target).or_default().push(RuleUse {
                site: u.site,
                scope,
                accession: accession.as_str(),
            });
        }
    }
    if by_target.is_empty() {
        return;
    }
    for rule in cv::rules() {
        if let Some(target_uses) = by_target.get(&rule.target) {
            check_rule(rule, target_uses, terms, report);
        }
    }
}

/// `X007`-`X009` for one rule. User parameters are allowed in every field
/// (format specification, "Params"), so only CV parameters are checked;
/// a value the lookup cannot judge is skipped.
fn check_rule(
    rule: &Rule,
    uses: &[RuleUse<'_>],
    terms: &dyn TermLookup,
    report: &mut Report<'_, '_>,
) {
    let mut seen: BTreeSet<(u32, &str)> = BTreeSet::new();
    let mut xor_scopes: BTreeMap<u32, BTreeMap<usize, &'static str>> = BTreeMap::new();
    for u in uses {
        let mut matched: Vec<(usize, &'static str)> = Vec::new();
        let mut any_unknown = false;
        let mut repeatable = false;
        for (idx, t) in rule.terms.iter().enumerate() {
            match matches(t, u.accession, terms) {
                Match::Yes => {
                    matched.push((idx, t.accession));
                    repeatable |= t.repeatable;
                }
                Match::Unknown => any_unknown = true,
                Match::No => {}
            }
        }
        let detail = || term(u.accession, None, Some(rule.id));
        if matched.is_empty() {
            if !any_unknown {
                let severity = rule.requirement.severity();
                report.add_at(Code::CvRule, severity, u.site, detail());
            }
            continue;
        }
        if rule.logic == Logic::Xor {
            let active = xor_scopes.entry(u.scope).or_default();
            for &(idx, acc) in &matched {
                active.entry(idx).or_insert(acc);
            }
            let non_subsumed = active
                .iter()
                .filter(|&(&i, &acc_i)| {
                    !active
                        .iter()
                        .any(|(&j, &acc_j)| i != j && terms.is_descendant(acc_i, acc_j))
                })
                .count();
            if non_subsumed > 1 {
                report.add(Code::CvRuleXor, u.site, detail());
            }
        }
        if !seen.insert((u.scope, u.accession)) && !repeatable {
            report.add(Code::CvRuleRepeat, u.site, detail());
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::{RuleUse, check_rule};
    use crate::cv::{Logic, Rule, RuleTerm, Target, Term, TermLookup};
    use crate::diag::code::Code;
    use crate::diag::severity::Requirement;
    use crate::model::document::MzTab;
    use crate::validate::report::{Report, Site};
    use crate::vocab::section::TableSection;

    struct TwoBranchLookup;
    impl TermLookup for TwoBranchLookup {
        fn covers(&self, prefix: &str) -> bool {
            prefix == "MS"
        }
        fn term(&self, _accession: &str) -> Option<Term<'_>> {
            None
        }
        fn is_descendant(&self, accession: &str, ancestor: &str) -> bool {
            matches!(
                (accession, ancestor),
                ("MS:10", "MS:1") | ("MS:20" | "MS:1", "MS:2")
            )
        }
    }

    #[test]
    fn xor_rule_across_multiple_uses_in_same_scope() {
        static RULE: Rule = Rule {
            id: "test_xor",
            target: Target::InstrumentAnalyzer,
            requirement: Requirement::Must,
            logic: Logic::Xor,
            terms: &[
                RuleTerm {
                    accession: "MS:100",
                    name: "branch a",
                    use_term: true,
                    allow_children: true,
                    repeatable: false,
                },
                RuleTerm {
                    accession: "MS:200",
                    name: "branch b",
                    use_term: true,
                    allow_children: true,
                    repeatable: false,
                },
            ],
        };
        assert!(TwoBranchLookup.term("MS:1").is_none());
        let mztab = MzTab::default();
        let mut report = Report::new(&mztab);
        let uses = [
            RuleUse {
                site: Site::Column(TableSection::Sme, 0),
                scope: 1,
                accession: "MS:100",
            },
            RuleUse {
                site: Site::Column(TableSection::Sme, 0),
                scope: 1,
                accession: "MS:100",
            },
            RuleUse {
                site: Site::Column(TableSection::Sme, 1),
                scope: 1,
                accession: "MS:200",
            },
        ];
        check_rule(&RULE, &uses, &TwoBranchLookup, &mut report);
        let findings = report.into_findings();
        assert!(findings.iter().any(|f| f.code == Code::CvRuleXor));
        assert!(findings.iter().any(|f| f.code == Code::CvRuleRepeat));
    }
}
