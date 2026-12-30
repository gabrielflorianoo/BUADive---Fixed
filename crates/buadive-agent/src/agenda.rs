//! What a new sentence means for the request being worked on. A request that the user left never
//! comes back by itself: it once reopened Paint and drew again after every other request.
use buadive_core::speech::{opening_no, No};
use buadive_core::SteerEvent;

#[derive(Debug)]
pub(crate) enum Change {
    /// The new request takes the place of the one before and of everything waiting.
    Replace(SteerEvent),
    Discard,
    /// Nothing that waits for its turn is done any more.
    DropWaiting,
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
    // "Não abre o YouTube" while something is being done: the comma may be missing.
    let same_sentence = active.session == ev.session && active.utterance == ev.utterance;
    let mut settled = ev.clone();
    match opening_no(&ev.text, Some(&active.text)) {
        No::Order(order) if ev.is_final => {
            settled.word_count = order.split_whitespace().count();
            settled.text = order;
        }
        // The only thing that is being done is not wanted.
        No::Forbids if ev.is_final && !same_sentence && buadive_core::speech::parts(&active.text).iter().filter(|p| p.asks).count() <= 1 => return Some(Change::Stop),
        _ => {}
    }
    let ev = &settled;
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
            if matches!(
                target,
                "original task" | "first task" | "previous"
                    | "previous one"
                    | "previous task"
                    | "earlier task"
                    | "paused task"
                    | "last task"
                    | "old task"
            ) {
                return Some(Change::DropWaiting);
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
    if ["agora ", "volta pr", "volte pr", "volta para ", "volte para ", "voltar para "]
        .iter()
        .any(|s| text.starts_with(s))
    {
        return Some(Change::Replace(ev.clone()));
    }
    // "E depois manda pro meu amigo" goes on with the request.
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
    // "Procura um notebook" … "vê qual tem a melhor avaliação" is one request with a pause in it.
    if builds_on(&text) {
        return None;
    }
    // Talk beside the work. It is heard, but the work goes on.
    if buadive_core::speech::is_remark(&ev.text) {
        return None;
    }
    Some(Change::Replace(ev.clone()))
}

/// Only makes sense after what was asked before: it picks from it or points back to it.
fn builds_on(text: &str) -> bool {
    const PICKS: &[&str] = &["vê qual", "veja qual", "ve qual", "me diz qual", "me fala qual", "escolhe ", "escolha ", "compara ", "compare ", "ordena ", "ordene ", "filtra ", "filtre ",
        "pega o primeiro", "pega a primeira", "clica no primeiro", "clica na primeira", "clica no segundo", "clica na segunda", "abre o primeiro", "abre a primeira"];
    PICKS.iter().any(|p| text.starts_with(p))
        || text.split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "dele" | "dela" | "deles" | "delas" | "disso" | "nele" | "nela" | "neles" | "nelas"))
}

/// "Também abre o Discord": one more thing, for after the request being worked on.
pub(crate) fn is_one_more(text: &str) -> bool {
    let text = clean(text);
    if let Some(rest) = text.strip_prefix("also ").or_else(|| text.strip_prefix("and ")) {
        return ["open ", "launch ", "switch to ", "look up ", "search for "].iter().any(|verb| rest.starts_with(verb));
    }
    text.strip_prefix("e também ").or_else(|| text.strip_prefix("também "))
        .is_some_and(|rest| ["abr", "pesquis", "procur"].iter().any(|verb| rest.starts_with(verb)))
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
        assert!(matches!(route(&first, &part), Some(Change::Replace(_))));
        assert!(route(&part, &voice(2, "open my file explorer")).is_none());
        assert!(route(&first, &voice(2, "and add a chimney")).is_none());
        assert!(is_one_more("also open Blender") && is_one_more("Também abre o Discord.") && !is_one_more("abre o Discord"));
        // From a real session: both of these made it drop what it was doing.
        assert!(route(&voice(1, "copia essa imagem e abra o site"), &voice(2, "Gente pagar.")).is_none());
        assert!(route(&voice(1, "Cancele o que você acabou de fazer, por favor."), &voice(2, "Tá bom?")).is_none());
        assert!(matches!(route(&voice(1, "copia essa imagem"), &voice(2, "Abra o Discord")), Some(Change::Replace(_))));
        assert!(matches!(
            route(&first, &voice(2, "scratch the first task")),
            Some(Change::DropWaiting)
        ));
        assert!(route(&first, &voice(2, "make it red")).is_none());
        assert!(route(&first, &voice(2, "Click use proper shapes")).is_none());
        assert!(route(&first, &SteerEvent::dom_change("scratch that")).is_none());
        assert!(matches!(
            route(&first, &SteerEvent::text_final("Open Calculator", 2)),
            Some(Change::Replace(_))
        ));
    }

    #[test]
    fn an_order_after_a_no_takes_the_place_of_the_task() {
        let first = voice(1, "abre o Discord");
        for text in ["Não, abre o YouTube", "Não abre o YouTube", "não não, abre o YouTube"] {
            assert!(matches!(route(&first, &voice(2, text)), Some(Change::Replace(ev)) if ev.text == "Abre o YouTube" && ev.word_count == 3), "{text}");
        }
        // This is what it is doing.
        assert!(matches!(route(&first, &voice(2, "Não abre o Discord")), Some(Change::Stop)));
        assert!(route(&voice(1, "abre o Discord e abre o YouTube"), &voice(2, "Não abre o YouTube")).is_none(), "the other one goes on");
        assert!(route(&first, &voice(2, "Não era esse")).is_none());
    }

    #[test]
    fn what_builds_on_the_request_does_not_replace_it() {
        let first = voice(1, "procura um notebook na Amazon");
        for next in ["Vê qual tem a melhor avaliação", "Escolhe o mais barato", "Clica no primeiro", "Me diz qual o preço dele", "Compara os três"] {
            assert!(route(&first, &voice(2, next)).is_none(), "{next}");
        }
        for new in ["Abre o Discord", "Fecha essa aba", "Pesquisa receitas de bolo"] {
            assert!(matches!(route(&first, &voice(2, new)), Some(Change::Replace(_))), "{new}");
        }
    }

    #[test]
    fn stopping_in_portuguese_drops_everything() {
        let first = voice(1, "feche o site");
        for text in ["Para", "Pare de fechar as abas", "Não feche mais nenhuma aba", "Chega", "Para com isso", "Não, ignoro, eu já falei para você parar.", "Não abra mais o Paint"] {
            assert!(matches!(route(&first, &voice(2, text)), Some(Change::Stop)), "{text}");
        }
        assert!(!matches!(route(&first, &voice(2, "Para o João, por favor")), Some(Change::Stop)));
    }

    #[test]
    fn portuguese_next_clause_stays_with_the_current_task() {
        let first = voice(1, "abre o Paint e desenha uma casa");
        for next in ["E depois envia pro meu amigo no Discord", "depois abre o Brave", "aí manda pra ele",
            "troca a cor pra azul", "pode continuar"] {
            assert!(route(&first, &voice(2, next)).is_none(), "{next}");
        }
        assert!(matches!(route(&first, &voice(2, "Agora abre o Brave")), Some(Change::Replace(_))));
        for other in ["Abre o Discord", "É hora de abrir o Brave", "Por que você abriu o Paint de novo?"] {
            assert!(matches!(route(&first, &voice(2, other)), Some(Change::Replace(_))), "{other}");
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
            Some(Change::DropWaiting)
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
