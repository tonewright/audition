use crate::{
    Evidence, Severity,
    native::runtime::Issue,
    report::{Output, Source},
};
use stave_intent::Intent;

pub fn check(facts: &Evidence, it: &Intent<'_>, src: &Source<'_>, out: &mut Output) {
    let Some(fingerprint) = &out.fingerprint else {
        out.skip(
            "runtime",
            "A readable export is required for runtime checks.",
        );
        return;
    };
    let review = facts.review(fingerprint, true);
    if facts.fingerprint == *fingerprint {
        out.runtime = Some(facts.runtime.clone())
    }
    for (check, reason) in review.skipped {
        out.skip(check, reason)
    }
    let sites = crate::native::runtime::Locations::new(facts, it, &review.issues);
    for issue in review.issues {
        let offset = sites.offset(&issue).unwrap_or_default();
        let loc = if src.text.is_char_boundary(offset) {
            src.at(stave_doc::Span {
                from: offset as u32,
                to: offset as u32,
            })
        } else {
            out.skip(
                "runtime_location",
                "The snapshot supplied an invalid source offset.",
            );
            src.beginning()
        };
        let code = issue.code();
        let related = sites.related(&issue);
        let msg = match issue {
            Issue::Plan(f) => {
                out.advise(loc, code, f.to_string());
                continue;
            }
            Issue::Observed(what) => format!("Recorded game observations: {what}."),
            Issue::Pull { slider, why } => {
                format!("Slider {slider:?} cannot pull the garment: {why}.")
            }
            Issue::Texture { object, word } => format!(
                "No unique texture for {object:?} and {word:?} in the supplied game tables."
            ),
        };
        out.add(loc, code, Severity::Warning, msg)
            .related
            .extend(related.iter().map(|&at| {
                src.at(stave_doc::Span {
                    from: at as u32,
                    to: at as u32,
                })
            }));
    }
}
