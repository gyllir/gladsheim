use serde_json::Value;

pub fn text(data: &Value) -> String {
    let mut out = match data["days"].as_u64() {
        Some(1) => "Tally for the last 24 hours\n".into(),
        Some(n) => format!("Tally for the last {n} days\n"),
        None => "Tally for all turns\n".into(),
    };
    let rows = data["rows"].as_array().unwrap();
    if rows.is_empty() {
        out.push_str("No turns or findings to show.\n");
    }
    for (title, fields, labels) in [
        (
            "Findings",
            "findings confirmed fixed rejected deferred open alone no_location not_checkable",
            "Reported Confirmed Fixed Rejected Deferred Open Alone No-location Not-checkable",
        ),
        (
            "Room answers, assignment steps and usage",
            "turns writer reviewer pass fix question input cached output reported_usd tool_issues unanswered",
            "Turns Writer Reviewer Pass Fix Question Input Cached Output USD Tools Unanswered",
        ),
    ] {
        let mut table = vec![
            labels
                .split_whitespace()
                .map(String::from)
                .collect::<Vec<_>>(),
        ];
        let mut names = vec!["Profile"];
        for row in rows {
            let name = row["profile"].as_str().unwrap();
            if name == "running session" && title != "Findings" {
                continue;
            }
            names.push(name);
            table.push(
                fields
                    .split_whitespace()
                    .map(|field| match &row[field] {
                        Value::Null => "-".into(),
                        Value::Number(n) if n.is_f64() => format!("{:.4}", n.as_f64().unwrap()),
                        value => value.to_string(),
                    })
                    .collect(),
            );
        }
        if names.len() == 1 {
            continue;
        }
        out.push_str(&format!("\n{title}\n"));
        let widths: Vec<_> = (0..table[0].len())
            .map(|i| table.iter().map(|r| r[i].len()).max().unwrap() + 1)
            .collect();
        let name_width = names
            .iter()
            .map(|n| n.len())
            .max()
            .unwrap()
            .min(120usize.saturating_sub(widths.iter().sum()).max(12));
        for (name, row) in names.into_iter().zip(table) {
            // Profile names are ASCII. Keep long names intact on their own lines.
            if name.len() > name_width {
                for part in name.as_bytes().chunks(120) {
                    out.push_str(&String::from_utf8_lossy(part));
                    out.push('\n');
                }
            }
            let name = if name.len() > name_width { "" } else { name };
            let mut line = format!("{name:name_width$}");
            for (value, width) in row.iter().zip(&widths) {
                if line.len() + width > 120 {
                    out.push_str(&line);
                    out.push('\n');
                    line = " ".repeat(name_width);
                }
                line.push_str(&format!("{value:>width$}"));
            }
            out.push_str(&line);
            out.push('\n');
        }
    }
    out.push_str("\nFixed also counts as confirmed. Each finding uses its first profile and latest revealed verdict.\n\
        Alone means confirmed in a room with at least two participants. No other profile reported the same place.\n\
        Places match on overlapping or adjacent lines in the same file.\n\
        No location counts all findings without a place. Blind points stay hidden. Erased rooms are absent.\n\
        Turns count room answers. Pass, fix and question are assignment verdicts. Tools shows turns with tool problems.\n\
        Usage includes interrupted turns and superseded or stopped rooms. Input includes cached tokens.\n\
        Unanswered counts ended turns without a recorded answer.\n\
        Only reported amounts are added. A dash means unavailable. A resumed session counts each turn once.\n\
        Days use the original turn time. Assignment steps share the assignment start time.\n");
    out
}

#[test]
fn fits_the_terminal() {
    let name = format!("claude:{}:high", "a".repeat(150));
    let out = text(
        &serde_json::json!({"rows":[{"profile":name,"input":123456789012_u64},{"profile":"running session"}]}),
    );
    assert!(out.lines().all(|l| l.len() <= 120));
    assert_eq!(out.matches("running session").count(), 1);
    assert!(out.contains("123456789012"));
}
