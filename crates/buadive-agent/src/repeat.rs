//! "Do this twenty times": the model writes the steps once and the program runs them, so it is
//! not asked again at every round. Each repeat is unrolled into plain steps, so that waiting,
//! the safety lock, "parar" and failures work as for any other step. Before every round a check
//! looks at the screen, and whatever is unexpected hands the request back to the model.
use buadive_providers::PlannedStep;
use buadive_uia::{UiSnapshot, WindowInfo};
use serde_json::{json, Value};

const MOST_ROUNDS: usize = 100;
const MOST_IN_A_ROUND: usize = 10;
/// Put before each round, and in place of a repeat that may not run.
pub(crate) const CHECK: &str = "repeat_check";
pub(crate) const REFUSED: &str = "repeat_refused";

/// Unrolls every `repeat` of a plan. A refused one ends the plan there, so no "done" follows it.
pub(crate) fn unroll(steps: Vec<PlannedStep>, snap: Option<&UiSnapshot>) -> Vec<PlannedStep> {
    if !steps.iter().any(|s| s.tool == "repeat") {
        return steps;
    }
    // Only the program makes these.
    let mut out = Vec::new();
    for step in steps.into_iter().filter(|s| s.tool != CHECK && s.tool != REFUSED) {
        if step.tool != "repeat" {
            out.push(step);
            continue;
        }
        match rounds(&step.args, snap) {
            Ok(all) => out.extend(all),
            Err(why) => {
                out.push(PlannedStep { tool: REFUSED.into(), args: json!({ "why": why }) });
                break;
            }
        }
    }
    out
}

fn rounds(args: &Value, snap: Option<&UiSnapshot>) -> Result<Vec<PlannedStep>, String> {
    let body = args["steps"].as_array().filter(|s| !s.is_empty() && s.len() <= MOST_IN_A_ROUND)
        .ok_or("repeat needs 1 to 10 steps")?;
    let items = args["items"].as_array();
    let times = items.map(Vec::len).or_else(|| args["times"].as_u64().map(|n| n as usize))
        .or_else(|| args["while_there"].is_string().then_some(MOST_ROUNDS))
        .ok_or("repeat needs times, items or while_there")?;
    if times == 0 || times > MOST_ROUNDS {
        return Err("repeat runs 1 to 100 rounds".into());
    }
    let mut body: Vec<PlannedStep> = body.iter().map(|s| PlannedStep {
        tool: s["tool"].as_str().unwrap_or("").trim().to_string(),
        args: if s["args"].is_object() { s["args"].clone() } else { json!({}) },
    }).collect();
    if body.iter().any(|s| matches!(s.tool.as_str(), "" | "repeat" | "done" | CHECK | REFUSED) || !s.args["pick"].is_null()) {
        return Err("repeat holds plain actions only".into());
    }
    // Numbers of elements change from round to round. Names don't.
    for step in &mut body {
        let name = step.args["id"].as_str().and_then(|id| snap?.find_node(Some(id), None)).map(|n| n.name.clone()).filter(|n| !n.trim().is_empty());
        if let (Some(name), Some(map)) = (name, step.args.as_object_mut()) {
            map.remove("id");
            map.insert("name".into(), name.into());
        }
    }
    let moves = body.iter().any(|s| matches!(s.tool.as_str(), "open_app" | "open_url" | "switch_tab" | "focus_window" | "window_control" | "open_path"));
    let front: Option<&WindowInfo> = snap.map(|s| &s.window);
    let mut out = Vec::new();
    for round in 0..times {
        out.push(PlannedStep { tool: CHECK.into(), args: json!({
            "round": round + 1, "of": times, "while_there": args["while_there"], "same_window": !moves,
            "skip": (times - round) * (body.len() + 1) - 1,
        }) });
        let item = items.map(|all| all[round].as_str().map_or_else(|| all[round].to_string(), str::to_owned));
        for step in &body {
            let mut args = step.args.clone();
            fill(&mut args, round + 1, item.as_deref());
            if risky(&step.tool, &args, front, moves) {
                return Err("sending, deleting, buying and closing are never repeated unchecked. Do them one step at a time".into());
            }
            out.push(PlannedStep { tool: step.tool.clone(), args });
        }
    }
    Ok(out)
}

fn fill(value: &mut Value, round: usize, item: Option<&str>) {
    match value {
        Value::String(text) => {
            let filled = text.replace("{n}", &round.to_string());
            *text = match item { Some(item) => filled.replace("{item}", item), None => filled };
        }
        Value::Array(all) => all.iter_mut().for_each(|v| fill(v, round, item)),
        Value::Object(map) => map.values_mut().for_each(|v| fill(v, round, item)),
        _ => {}
    }
}

fn risky(tool: &str, args: &Value, front: Option<&WindowInfo>, moves: bool) -> bool {
    let enter = args["press_enter"] == true || args["keys"].as_str().is_some_and(|k| k.to_ascii_lowercase().contains("enter"));
    // Where the Enter lands is not known once the round changes windows.
    enter && moves
        || buadive_providers::is_consequential_step(tool, args)
        || tool == "click" && args["name"].as_str().is_some_and(|n| buadive_core::portuguese::is_risky_button(n))
        || crate::guard::check(tool, args, "", false, front) != crate::guard::Verdict::Go
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(args: Value) -> Vec<PlannedStep> {
        unroll(vec![PlannedStep { tool: "repeat".into(), args }, PlannedStep { tool: "done".into(), args: json!({}) }], None)
    }

    #[test]
    fn a_repeat_is_unrolled_with_a_check_before_each_round() {
        let all = plan(json!({"items": ["Ana", "Bia"], "steps": [{"tool": "type_text", "args": {"text": "{n}. {item}"}}, {"tool": "hotkey", "args": {"keys": "tab"}}]}));
        let tools: Vec<&str> = all.iter().map(|s| s.tool.as_str()).collect();
        assert_eq!(tools, [CHECK, "type_text", "hotkey", CHECK, "type_text", "hotkey", "done"]);
        assert_eq!(all[4].args["text"], "2. Bia");
        // Skipping from the first check lands on "done".
        assert_eq!((all[0].args["skip"].as_u64(), all[3].args["skip"].as_u64()), (Some(5), Some(2)));
    }

    #[test]
    fn what_cannot_be_taken_back_is_not_repeated_and_nothing_follows_it() {
        for args in [
            json!({"times": 3, "steps": [{"tool": "click", "args": {"name": "Excluir"}}]}),
            json!({"times": 3, "steps": [{"tool": "click", "args": {"name": "Send"}}]}),
            json!({"times": 500, "steps": [{"tool": "scroll", "args": {}}]}),
            json!({"steps": [{"tool": "scroll", "args": {}}]}),
            json!({"times": 2, "steps": [{"tool": "repeat", "args": {}}]}),
        ] {
            let all = plan(args.clone());
            assert_eq!((all.len(), all[0].tool.as_str()), (1, REFUSED), "{args}");
        }
    }
}
