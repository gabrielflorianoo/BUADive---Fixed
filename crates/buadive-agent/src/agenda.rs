//! Only user events can change the stack. Each paused goal owns its progress and verification state.
use buadive_core::SteerEvent;
use buadive_uia::WindowInfo;

#[derive(Clone, Debug)]
pub(crate) struct Paused {
    pub input: SteerEvent,
    pub prefix: String,
    pub actions: Vec<String>,
    pub last_result: String,
    pub window: Option<WindowInfo>,
    pub verify: bool,
    pub passes: usize,
    pub round: usize,
    /// Tabs already closed for it, which count when it goes on.
    pub closed: usize,
}

impl Paused {
    /// A request that has not begun.
    pub fn waiting(input: SteerEvent) -> Self {
        Self { input, prefix: String::new(), actions: Vec::new(), last_result: String::new(), window: None, verify: false, passes: 0, round: 0, closed: 0 }
    }
}

/// Lines up more things to close, so that they are done next and in order.
pub(crate) fn line_up(pending: &mut Vec<Paused>, more: &mut std::collections::VecDeque<SteerEvent>) {
    pending.extend(more.drain(..).rev().map(Paused::waiting));
}

#[derive(Debug)]
pub(crate) enum Change {
    Interrupt(SteerEvent),
    Replace(SteerEvent),
    Discard,
    DropPrevious,
    DropOriginal,
    Stop,
    Finished,
}

fn clean(s: &str) -> String {
    s.trim()
        .trim_end_matches(['.', '!', '?', ','])
        .to_lowercase()
        .replace('’', "'")
}

/// A VAD boundary after a determiner isn't a new task, even if the
/// recognizer emitted a final transcript for the first half.
pub(crate) fn unfinished_request(s: &str) -> bool {
    let text = clean(s);
    if buadive_core::portuguese::is_unfinished(&text) {
        return true;
    }
    ["draw a", "draw an", "draw the", "paint a", "sketch a", "open the",
     "find the", "search for", "show me where", "make a", "create a", "like a"]
        .iter().any(|tail| text == *tail || text.ends_with(&format!(" {tail}")))
}

pub(crate) fn route(active: &SteerEvent, ev: &SteerEvent) -> Option<Change> {
    if !ev.is_user_intent() {
        return None;
    }
    let raw = clean(&ev.text);
    let mut text = raw.as_str();
    loop {
        let before = text;
        for lead in [
            "please ",
            "okay ",
            "ok ",
            "alright ",
            "uh ",
            "um ",
            "so ",
            "well ",
            "no ",
            "bro ",
            "actually ",
            "actually, ",
            "wait, ",
        ] {
            if let Some(rest) = text.strip_prefix(lead) {
                text = rest.trim_start_matches([' ', ',']);
            }
        }
        if text == before {
            break;
        }
    }
    let text = text.strip_suffix(" please").unwrap_or(text);
    if matches!(
        text,
        "stop"
            | "cancel"
            | "abort"
            | "stop now"
            | "stop everything"
            | "cancel all"
            | "cancel everything"
            | "cancel all tasks"
            | "scratch everything"
    ) || buadive_core::speech::is_stop_all(text) {
        return Some(Change::Stop);
    }
    for verb in [
        "scratch",
        "cancel",
        "drop",
        "forget",
        "skip",
        "don't do",
        "do not do",
        "don't resume",
    ] {
        if let Some(target) = text.strip_prefix(verb).and_then(|s| s.strip_prefix(' ')) {
            let target = target.strip_prefix("the ").unwrap_or(target);
            if matches!(target, "original task" | "first task") {
                return Some(Change::DropOriginal);
            }
            if matches!(
                target,
                "previous"
                    | "previous one"
                    | "previous task"
                    | "earlier task"
                    | "paused task"
                    | "last task"
                    | "old task"
            ) {
                return Some(Change::DropPrevious);
            }
        }
    }
    for phrase in [
        "scratch that",
        "scratch this",
        "cancel this",
        "cancel that",
        "forget that",
        "forget this",
        "don't do that",
        "do not do that",
        "don't do it",
        "do not do it",
        "don't do this",
        "cancel the current task",
        "never mind",
        "nevermind",
        "this is good enough",
        "that's good enough",
        "thats good enough",
    ] {
        if let Some(tail) = text.strip_prefix(phrase) {
            if !tail.is_empty() && !tail.starts_with([' ', ',', '.']) {
                continue;
            }
            let rest = tail.trim_start_matches([' ', ',', '.']);
            let rest = rest.strip_prefix("and ").unwrap_or(rest).trim();
            let rest_clean = rest
                .trim_start_matches("scratches ")
                .trim_start_matches("scratch ")
                .trim();
            let is_filler_tail = rest_clean.is_empty()
                || rest_clean.split_whitespace().all(|w| {
                    matches!(
                        w.trim_matches(|c: char| !c.is_alphanumeric()),
                        "task"
                            | "one"
                            | "anymore"
                            | "any"
                            | "more"
                            | "again"
                            | "now"
                            | "and"
                            | "uh"
                            | "um"
                            | "can"
                            | "could"
                            | "would"
                            | "you"
                            | "please"
                            | "okay"
                            | "ok"
                            | "so"
                            | "well"
                            | "bro"
                    )
                });
            if is_filler_tail {
                return Some(Change::Discard);
            }
            let mut next = ev.clone();
            // Keep the user's original casing for paths and text to type.
            if let Some(index) = ev.text.to_ascii_lowercase().rfind(rest_clean) {
                next.text = ev.text[index..].trim().to_owned();
            } else {
                next.text = rest_clean.to_owned();
            }
            next.word_count = next.text.split_whitespace().count();
            return Some(Change::Replace(next));
        }
    }
    // Mid-sentence self-reversal during streaming speech, e.g.
    // "Open Notepad and actually scratch that, open Calculator and compute 25 * 4"
    for marker in [
        " scratch that",
        " never mind",
        " nevermind",
        " forget that",
        " cancel that",
    ] {
        if let Some(pos) = text.rfind(marker) {
            let tail = text[pos + marker.len()..].trim_start_matches([' ', ',', '.']);
            let tail = tail.strip_prefix("and ").unwrap_or(tail).trim();
            if tail.is_empty() {
                return Some(Change::Discard);
            }
            let mut next = ev.clone();
            if let Some(index) = ev.text.to_ascii_lowercase().rfind(tail) {
                next.text = ev.text[index..].trim().to_owned();
            } else {
                next.text = tail.to_owned();
            }
            next.word_count = next.text.split_whitespace().count();
            return Some(Change::Replace(next));
        }
    }
    if !active.is_final && active.session == ev.session && active.utterance == ev.utterance {
        return None;
    }
    if text == clean(&active.text) {
        return None;
    }
    if text.ends_with(" instead")
        || text.starts_with("instead ")
        || [
            "okay now ",
            "okay, now ",
            "ok now ",
            "ok, now ",
            "now ",
            "i didn't say ",
            "i didnt say ",
            "no, not ",
            "no not ",
            "not the ",
            "no, close ",
            "no close ",
            "go back to ",
            "back to ",
            "return to ",
            "switch back to ",
            "switch to ",
            "why did you ",
            "please close this",
            "close this app",
            "close the desktop app",
        ]
        .iter()
        .any(|p| text.starts_with(p))
    {
        return Some(Change::Replace(ev.clone()));
    }
    if let Some(rest) = text
        .strip_prefix("also ")
        .or_else(|| text.strip_prefix("and "))
    {
        if ["open ", "launch ", "switch to ", "look up ", "search for "]
            .iter()
            .any(|prefix| rest.starts_with(prefix))
        {
            return Some(Change::Interrupt(ev.clone()));
        }
    }
    if let Some(rest) = text.strip_prefix("também ") {
        if ["abr", "pesquis", "procur"].iter().any(|verb| rest.starts_with(verb)) {
            return Some(Change::Interrupt(ev.clone()));
        }
    }
    if ["agora ", "volta pr", "volte pr", "volta para ", "volte para ", "voltar para "]
        .iter()
        .any(|s| text.starts_with(s))
    {
        return Some(Change::Replace(ev.clone()));
    }
    // "E depois manda pro meu amigo" goes on with the request. Pausing the drawing for it
    // would bring the first app back as soon as the message is sent.
    if [
        "e ", "aí ", "daí ", "depois ", "então ", "em seguida ", "também ", "mas ", "com ", "sem ", "até ",
        "faz ele ", "faz ela ", "faça ele ", "faça ela ", "muda ", "mude ", "troca ", "troque ", "usa ", "não ", "não, ", "nas ", "pode ",
        "quis dizer ", "eu quis dizer ", "na verdade ",
    ]
    .iter()
    .any(|s| text.starts_with(s))
        || buadive_core::portuguese::is_fragment(text)
        || matches!(text, "sim" | "não" | "isso" | "pode" | "continua" | "continue" | "pode continuar")
    {
        return None;
    }
    if active.session.is_some() && active.session == ev.session && unfinished_request(&active.text) {
        return None;
    }
    // Refinements and the next clause of a spoken command stay with the active goal.
    if [
        "and ",
        "then ",
        "also ",
        "with ",
        "but ",
        "make it ",
        "make that ",
        "change it ",
        "change the ",
        "use ",
        "click use ",
        "like use ",
        "no ",
        "no, ",
        "wait no",
        "i meant ",
        "i mean ",
        "actually, make ",
        "actually make ",
        "actually change ",
        "actually use ",
    ]
    .iter()
    .any(|s| text.starts_with(s))
        || matches!(
            text,
            "yes" | "no" | "ok" | "okay" | "continue" | "go ahead" | "yes please"
        )
    {
        return None;
    }
    Some(Change::Interrupt(ev.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn voice(id: u64, s: &str) -> SteerEvent {
        SteerEvent::voice_final(s, s.split_whitespace().count())
            .in_session(8)
            .in_utterance(id)
    }

    #[test]
    fn distinguish_voice_and_keyboard_interruptions_from_live_edits() {
        let first = voice(1, "draw a house");
        let part = SteerEvent::voice_partial("open my file", "open my file", 3)
            .in_session(8)
            .in_utterance(2);
        assert!(matches!(route(&first, &part), Some(Change::Interrupt(_))));
        assert!(route(&part, &voice(2, "open my file explorer")).is_none());
        assert!(route(&first, &voice(2, "and add a chimney")).is_none());
        assert!(matches!(
            route(&first, &voice(2, "also open Blender")),
            Some(Change::Interrupt(_))
        ));
        assert!(matches!(
            route(&first, &voice(2, "scratch the first task")),
            Some(Change::DropOriginal)
        ));
        assert!(route(&first, &voice(2, "make it red")).is_none());
        assert!(route(&first, &voice(2, "Click use proper shapes")).is_none());
        assert!(route(&first, &SteerEvent::dom_change("scratch that")).is_none());
        assert!(matches!(
            route(&first, &SteerEvent::text_final("Open Calculator", 2)),
            Some(Change::Interrupt(_))
        ));
    }

    #[test]
    fn stopping_in_portuguese_drops_everything() {
        let first = voice(1, "feche o site");
        for text in ["Para", "Pare de fechar as abas", "Não feche mais nenhuma aba", "Chega", "Para com isso"] {
            assert!(matches!(route(&first, &voice(2, text)), Some(Change::Stop)), "{text}");
        }
        assert!(!matches!(route(&first, &voice(2, "Para o João, por favor")), Some(Change::Stop)));
    }

    #[test]
    fn more_things_to_close_wait_in_order() {
        let mut pending = Vec::new();
        line_up(&mut pending, &mut [voice(2, "feche o site"), voice(3, "fecha isso")].into());
        assert_eq!([pending.pop().unwrap().input.text, pending.pop().unwrap().input.text], ["feche o site", "fecha isso"]);
    }

    #[test]
    fn portuguese_next_clause_stays_with_the_current_task() {
        let first = voice(1, "abre o Paint e desenha uma casa");
        for next in ["E depois envia pro meu amigo no Discord", "depois abre o Brave", "aí manda pra ele",
            "troca a cor pra azul", "pode continuar"] {
            assert!(route(&first, &voice(2, next)).is_none(), "{next}");
        }
        assert!(matches!(route(&first, &voice(2, "Agora abre o Brave")), Some(Change::Replace(_))));
        for other in ["também abre o Discord", "Abre o Discord", "É hora de abrir o Brave"] {
            assert!(matches!(route(&first, &voice(2, other)), Some(Change::Interrupt(_))), "{other}");
        }
    }

    /// From a real session: each second half became a task of its own, and "tela inteira" was
    /// taken as an order.
    #[test]
    fn the_rest_of_a_split_portuguese_sentence_joins_it() {
        for (said, rest) in [
            ("Tire uma Print só desse cachorro, não tire Print da.", "Tela inteira e mande para o meu amigo no discord."),
            ("Eu quero que você mande a print.", "Do cachorro"),
            ("Apague essa print que você enviou por último.", "Não essa."),
            ("Apague essa print que você enviou por último.", "A foto do discord"),
            ("Mande a foto do cachorro.", "Pode mandar?"),
        ] {
            assert!(route(&voice(1, said), &voice(2, rest)).is_none(), "{said} / {rest}");
        }
    }

    #[test]
    fn voice_pause_before_the_subject_does_not_push_a_task() {
        assert!(route(&voice(1,"Can you draw a"), &voice(2,"car like a")).is_none());
        assert!(route(&voice(2,"Can you draw a car like a"), &voice(3,"Lamborghini")).is_none());
        assert!(!unfinished_request("Draw a Lamborghini"));
    }

    #[test]
    fn corrections_and_sequential_now_commands_replace_instead_of_stacking_ghosts() {
        let active = voice(1, "open WhatsApp");
        for cmd in [
            "Okay, now go to LinkedIn",
            "Now can you open Saim chat",
            "I didn't say YouTube, I said WhatsApp",
            "No, not the app in the browser",
            "Go back to Dia",
            "Why did you open Chrome?",
            "Please close this app",
        ] {
            assert!(
                matches!(route(&active, &voice(2, cmd)), Some(Change::Replace(_))),
                "expected Replace for: {cmd}"
            );
        }
    }

    #[test]
    fn explicit_discards_do_not_resurrect_the_current_goal() {
        let first = voice(1, "draw a house");
        for phrase in ["scratch that", "don't do it anymore", "never mind"] {
            assert!(matches!(
                route(&first, &voice(2, phrase)),
                Some(Change::Discard)
            ));
        }
        assert!(matches!(
            route(&first, &voice(2, "don't do the previous task")),
            Some(Change::DropPrevious)
        ));
        assert!(matches!(
            route(&first, &voice(2, "stop everything")),
            Some(Change::Stop)
        ));
        let Some(Change::Replace(ev)) = route(&first, &voice(2, "Scratch that, open Paint")) else {
            panic!()
        };
        assert_eq!(ev.text, "open Paint");

        // Filler-prefixed discards with dangling filler tails MUST discard cleanly (never stack zombies!)
        assert!(matches!(
            route(&first, &voice(2, "Okay okay scratch this uh can you")),
            Some(Change::Discard)
        ));
        assert!(matches!(
            route(&first, &voice(2, "Okay this is good enough")),
            Some(Change::Discard)
        ));
        let Some(Change::Replace(ev2)) = route(
            &first,
            &voice(2, "Okay this is good enough can you open my LinkedIn"),
        ) else {
            panic!("expected Replace after good-enough transition")
        };
        assert_eq!(ev2.text, "can you open my LinkedIn");
    }
}
