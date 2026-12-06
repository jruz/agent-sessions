use crate::core::audit::scan;
use crate::utils::output::Output;

pub async fn report(query: &scan::Query) -> Output {
    match scan::run(query).await {
        Ok(report) => render(query, &report),
        Err(error) => failure(&error),
    }
}

pub fn failure(error: &scan::Error) -> Output {
    Output {
        diagnostics: vec![format!("error: {error}")],
        text: String::new(),
        success: false,
    }
}

fn render(query: &scan::Query, report: &scan::Report) -> Output {
    let mut diagnostics: Vec<_> = report
        .issues
        .iter()
        .map(|issue| format!("warning: {issue}"))
        .collect();
    if let Err(error) = scan::require_match(query, report) {
        diagnostics.push(format!("error: {error}"));
        return Output {
            diagnostics,
            text: String::new(),
            success: false,
        };
    }
    let text = if report.rows.is_empty() {
        String::new()
    } else {
        let header = match query {
            scan::Query::Tools { .. } => "AGENT\tPROJECT\tSESSION\tTIME\tOUTCOME\tREF",
            scan::Query::Show { .. } => {
                "FOCUS\tAGENT\tPROJECT\tSESSION\tTIME\tOUTCOME\tREF\tARGUMENTS"
            }
        };
        let rows = report.rows.join("\n");
        format!("{header}\n{rows}\n")
    };
    Output {
        diagnostics,
        text,
        success: true,
    }
}
