use super::{Error, Intent, Output, Source, links};

pub(crate) fn emit(issues: Vec<links::Issue>, it: &Intent<'_>, src: &Source<'_>, out: &mut Output) {
    use links::Level;
    for issue in issues {
        if matches!(
            issue.code,
            "SHADER001"
                | "TEAR001"
                | "RESOURCE001"
                | "RENDER001"
                | "PASS001"
                | "PARAM001"
                | "REGISTER001"
                | "INPUT001"
        ) {
            out.explained(it.tree.key_span(issue.at));
            out.explained(issue.span);
        }
        let location = src.at(issue.span);
        let name = it.key(issue.at);
        if issue.level == Level::Unknown {
            if matches!(
                issue.code,
                "pieces" | "components" | "placement" | "input_parts"
            ) {
                out.skip(issue.code, issue.message)
            } else {
                let text = &src.text[location.start..location.end];
                let kind = if issue.code == "REF003" {
                    "UncheckedMaterial"
                } else {
                    "UncheckedMesh"
                };
                out.skip(
                    "references",
                    format!(
                        "Insufficient context for {text:?} at line {} ({kind}).",
                        location.line
                    ),
                );
            }
            continue;
        }
        let message = match issue.code {
            "REF001" => format!(
                "Unused material {}.",
                &src.text[location.start..location.end]
            ),
            "PIECE001" => format!("No exported piece matches {name:?}."),
            "WEAR001" => {
                format!("No part or exported piece named {name:?} can wear this assignment.")
            }
            _ => issue.message,
        };
        let advice = issue.level == Level::Advice;
        let finding = out.add(
            location,
            issue.code,
            if advice {
                crate::Severity::Warning
            } else {
                Error
            },
            message,
        );
        if advice {
            finding.category = crate::Category::Advice
        }
        finding.suggestion = issue.suggestion;
        finding.related = issue.related.into_iter().map(|v| src.at(v.span)).collect();
    }
}
