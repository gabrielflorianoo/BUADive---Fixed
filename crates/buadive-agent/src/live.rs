//! A sentence that is still being spoken, part by part. Each part is done as soon as the user
//! moves on to the next one, and the end of the sentence only adds what is missing.
use crate::local::{follow_up, same_action, LocalLaunch};
use buadive_core::{portuguese, speech, SteerEvent, SteerSignal};
use buadive_cursor::AppCatalog;
use serde_json::Value;
use std::collections::VecDeque;
use tokio::sync::broadcast::{error::RecvError, error::TryRecvError, Receiver};

#[derive(Debug, Clone, PartialEq, Eq)]
enum State {
    New,
    /// Finished, with what came out of it.
    Done(String),
    /// Must wait for the end of the sentence: it destroys something, or words are missing.
    Held,
    /// The model got ready for it while it was still being said.
    Prepared,
}

#[derive(Debug, Clone)]
struct Part {
    text: String,
    so_far: String,
    asks: bool,
    /// Still being said.
    draft: bool,
    state: State,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Next {
    /// Runs without the model.
    Local(String),
    /// Number of the part that the model has to do.
    Think(usize),
    Nothing,
}

#[derive(Debug, Default)]
pub(crate) struct Live {
    parts: Vec<Part>,
    /// The model did at least one part, so the end needs a comparison.
    pub thought: bool,
    /// The user turned live chat off: the model hears the whole sentence first.
    pub model_waits: bool,
}

/// What is left once the sentence is complete.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Rest {
    pub todo: Vec<String>,
    /// Told without asking for anything. The agent should know it later.
    pub told: String,
}

impl Live {
    pub(crate) fn hear(&mut self, ev: &SteerEvent) {
        let index = ev.revision as usize;
        // Parts from before the agent listened ask for nothing it could still do.
        while self.parts.len() < index {
            self.parts.push(Part { text: String::new(), so_far: String::new(), asks: false, draft: false, state: State::New });
        }
        let asks = speech::parts(&ev.text).iter().any(|p| p.asks);
        let draft = ev.signal == SteerSignal::Draft;
        let part = Part { text: ev.text.clone(), so_far: ev.stable_prefix.clone(), asks, draft, state: State::New };
        match self.parts.get_mut(index) {
            // A draft never takes the place of the finished part.
            Some(old) if draft && !old.draft && !old.text.is_empty() => {}
            Some(old) if old.state == State::New || old.state == State::Prepared && !draft => *old = part,
            Some(_) => {}
            None => self.parts.push(part),
        }
        // "Abre o Discord, não, abre o Spotify": what was taken back is not done any more.
        if !draft && speech::taken_back_midway(&ev.stable_prefix).is_some() {
            let kept = speech::parts(&speech::taken_back_midway(&ev.stable_prefix).unwrap_or_default());
            for old in self.parts.iter_mut().take(index).filter(|p| matches!(p.state, State::New | State::Prepared | State::Held)) {
                if !kept.iter().any(|k| speech::same_part(&k.text, &old.text)) {
                    old.state = State::Done("taken back by the user".into());
                    old.asks = false;
                }
            }
        }
    }

    pub(crate) fn text(&self, i: usize) -> &str {
        self.parts.get(i).map_or("", |p| &p.text)
    }

    pub(crate) fn so_far(&self, i: usize) -> &str {
        self.parts.get(i).map_or("", |p| &p.so_far)
    }

    /// The first part that is not done yet. `ran` are the local actions taken so far.
    pub(crate) fn next(&mut self, ran: &[(&'static str, Value)], apps: Option<&AppCatalog>) -> Next {
        for i in 0..self.parts.len() {
            if self.parts[i].state != State::New || !self.parts[i].asks {
                continue;
            }
            if self.parts[i].draft {
                if self.model_waits { continue; }
                self.thought = true;
                return Next::Think(i);
            }
            match self.local(i, apps) {
                Some((_, l)) if ran.iter().any(|(tool, args)| same_action(tool, args, l.tool, &l.args)) => {
                    self.parts[i].state = State::Done("done".into());
                }
                Some((step, l)) => {
                    if crate::guard::check(l.tool, &l.args, &self.parts[i].text, false, None) == crate::guard::Verdict::Go {
                        self.parts[i].state = State::Done("done".into());
                        return Next::Local(step);
                    }
                    self.parts[i].state = State::Held;
                }
                None if self.model_waits => continue,
                None => return Next::Think(i),
            }
        }
        Next::Nothing
    }

    /// Whether another part waits after this one, for the second AI to prepare.
    pub(crate) fn after(&self, i: usize, apps: Option<&AppCatalog>) -> Option<usize> {
        (i + 1..self.parts.len()).find(|&n| self.parts[n].asks && !self.parts[n].draft && self.parts[n].state == State::New && self.local(n, apps).is_none())
    }

    /// The parts after that one which wait too, so that all of them are prepared at once.
    pub(crate) fn rest_after(&self, i: usize, apps: Option<&AppCatalog>) -> Vec<String> {
        std::iter::successors(self.after(i, apps), |&n| self.after(n, apps)).skip(1).map(|n| self.parts[n].text.clone()).collect()
    }

    pub(crate) fn waiting(&self) -> bool {
        self.parts.iter().any(|p| p.asks && !p.draft && p.state == State::New)
    }

    /// The local action for a part. "Pesquisa gatos" means the site that was opened before it.
    fn local(&self, i: usize, apps: Option<&AppCatalog>) -> Option<(String, LocalLaunch)> {
        let part = &self.parts[i];
        let in_context = portuguese::steps(&part.so_far).pop();
        in_context.into_iter().chain([part.text.clone()]).find_map(|step| follow_up(&step, true, apps).map(|l| (step, l)))
    }

    /// True once a part was done or is being held. Getting ready for one is not doing it.
    pub(crate) fn has_worked(&self) -> bool {
        self.parts.iter().any(|p| matches!(p.state, State::Done(_) | State::Held))
    }

    pub(crate) fn is_draft(&self, i: usize) -> bool {
        self.parts.get(i).is_some_and(|p| p.draft)
    }

    /// The model got ready for a part that is still being said. It is done later, in full.
    pub(crate) fn prepared(&mut self, i: usize) {
        if let Some(part) = self.parts.get_mut(i).filter(|p| p.draft) {
            part.state = State::Prepared;
        }
    }

    pub(crate) fn done(&mut self, i: usize, result: &str) {
        self.thought = true;
        if let Some(part) = self.parts.get_mut(i) {
            part.state = State::Done(result.chars().take(200).collect());
        }
    }

    pub(crate) fn hold(&mut self, i: usize) {
        self.thought = true;
        if let Some(part) = self.parts.get_mut(i) {
            part.state = State::Held;
        }
    }

    /// Compares the finished sentence with what was done while it was spoken.
    pub(crate) fn finish(&self, sentence: &str, ran: &[(&'static str, Value)], apps: Option<&AppCatalog>) -> Rest {
        let mut used = vec![false; self.parts.len()];
        let (mut rest, mut so_far) = (Rest::default(), String::new());
        let meant = speech::taken_back_midway(sentence);
        for part in speech::parts(meant.as_deref().unwrap_or(sentence)) {
            so_far = speech::join_parts([so_far.as_str(), &part.text]);
            let handled = (0..self.parts.len()).find(|&i| {
                !used[i] && matches!(self.parts[i].state, State::Done(_)) && speech::same_part(&self.parts[i].text, &part.text)
            });
            if let Some(i) = handled {
                used[i] = true;
                continue;
            }
            let step = portuguese::steps(&so_far).pop().unwrap_or_default();
            if [step.as_str(), &part.text].iter().any(|s| follow_up(s, true, apps).is_some_and(|l| ran.iter().any(|(t, a)| same_action(t, a, l.tool, &l.args)))) {
                continue;
            }
            if part.asks {
                rest.todo.push(part.text);
            } else if rest.todo.is_empty() {
                rest.told = format!("{} {}", rest.told, part.text).trim().to_string();
            } else {
                // It may be what the request before it is about, such as a story to write down.
                rest.todo.push(part.text);
            }
        }
        // A held request like "escreva essa história" needs the story that followed it.
        rest
    }

    /// What was understood so far and how far each part is, for the user to read while talking.
    pub(crate) fn checklist(&self) -> String {
        let lines: Vec<String> = self.parts.iter().filter(|p| p.asks && !p.draft).map(|p| {
            let mut text: String = p.text.trim_end_matches(['.', ',']).chars().take(48).collect();
            if p.text.chars().count() > 48 { text.push('…'); }
            match p.state {
                State::Done(_) => format!("✓ {text}"),
                State::Held => format!("⏸ {text} (quando você terminar)"),
                _ => format!("… {text}"),
            }
        }).collect();
        // The box shows one page: of a long list the newest steps count.
        let mut from = lines.len();
        let mut room = 220;
        while from > 0 && lines[from - 1].chars().count() < room {
            from -= 1;
            room -= lines[from].chars().count() + 1;
        }
        lines[from..].join("\n")
    }

    /// For the model: what is already done.
    pub(crate) fn note(&self) -> String {
        let done: Vec<String> = self.parts.iter().filter_map(|p| match &p.state {
            State::Done(result) => Some(format!("\"{}\" ({result})", p.text)),
            _ => None,
        }).collect();
        if done.is_empty() { String::new() } else { format!("Already done while the user spoke, never repeat: {}.", done.join("; ")) }
    }
}

/// The user's events, with the parts of a spoken sentence set aside so that none gets lost
/// while the agent is busy with an earlier one.
pub(crate) struct Ears<'a> {
    rx: &'a mut Receiver<SteerEvent>,
    parts: Vec<SteerEvent>,
    /// The sentence that the agent works on.
    utterance: Option<u64>,
    /// Other sentences that ask for nothing. They don't interrupt the work.
    pub told: Vec<String>,
    /// The agent is closing something and does nothing else for this sentence.
    closing: bool,
    /// More things to close and "também abre…", each its own request. They wait for their turn.
    pub more: VecDeque<SteerEvent>,
}

impl<'a> Ears<'a> {
    pub(crate) fn new(rx: &'a mut Receiver<SteerEvent>, utterance: Option<u64>) -> Self {
        Self { rx, parts: Vec::new(), utterance, told: Vec::new(), closing: false, more: VecDeque::new() }
    }

    fn keep(&mut self, mut ev: SteerEvent) -> SteerEvent {
        if matches!(ev.signal, SteerSignal::Part | SteerSignal::Draft) {
            self.parts.push(ev.clone());
        } else if ev.is_user_intent() && ev.is_final && ev.utterance.is_some() && ev.utterance != self.utterance && speech::is_story(&ev.text) {
            self.told.push(ev.text.clone());
            ev.source = buadive_core::SteerSource::SystemRecovery;
        } else if ev.is_user_intent() && ev.is_final && (ev.utterance.is_none() || ev.utterance != self.utterance)
            && (self.closing && speech::closing(&ev.text).is_some_and(|c| c.only) || crate::agenda::is_one_more(&ev.text))
        {
            self.more.push_back(ev.clone());
            ev.source = buadive_core::SteerSource::SystemRecovery;
        }
        ev
    }

    pub(crate) async fn recv(&mut self) -> Result<SteerEvent, RecvError> {
        let ev = self.rx.recv().await?;
        Ok(self.keep(ev))
    }

    pub(crate) fn try_recv(&mut self) -> Result<SteerEvent, TryRecvError> {
        let ev = self.rx.try_recv()?;
        Ok(self.keep(ev))
    }

    /// Another part of the sentence came, so there is more to do than to wait for its end.
    pub(crate) fn has_parts(&self) -> bool {
        self.parts.iter().any(|p| p.signal == SteerSignal::Part)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.rx.is_empty()
    }

    /// Tells which sentence is being worked on.
    pub(crate) fn work_on(&mut self, input: &SteerEvent) {
        self.utterance = input.utterance;
        self.closing = speech::closing(&input.text).is_some_and(|c| c.only);
    }

    /// Hands the parts of this utterance over to `live`.
    pub(crate) fn tell(&mut self, live: &mut Live, utterance: Option<u64>) {
        self.utterance = utterance;
        for ev in self.parts.drain(..).filter(|ev| ev.utterance == utterance) {
            live.hear(&ev);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn heard(sentence: &str) -> Live {
        let (mut live, mut so_far) = (Live::default(), String::new());
        for (i, p) in speech::parts(sentence).into_iter().enumerate() {
            so_far = speech::join_parts([so_far.as_str(), &p.text]);
            live.hear(&SteerEvent::part(p.text, so_far.clone(), i));
        }
        live
    }

    #[test]
    fn of_a_long_list_the_newest_steps_are_shown() {
        let mut live = Live::default();
        for i in 0..12 {
            let text = format!("abre a pasta de número {i} do projeto");
            live.hear(&SteerEvent::part(text.clone(), text, i));
        }
        let list = live.checklist();
        assert!(list.chars().count() <= 220 && list.ends_with("número 11 do projeto") && !list.contains("número 0 "), "{list}");
    }

    #[test]
    fn the_flower_is_drawn_and_painted_during_the_sentence() {
        let ran = [("open_app", json!({"app": "paint"}))];
        let mut live = heard("Abra o Paint e desenhe uma flor e");
        assert_eq!(live.next(&ran, None), Next::Think(1), "Paint is already open");
        assert_eq!(live.text(1), "desenhe uma flor");
        live.done(1, "Flor desenhada");
        assert_eq!(live.next(&ran, None), Next::Nothing);
        // The sentence ended. Only painting is left.
        let rest = live.finish("Abra o Paint e desenhe uma flor e pinte ela de rosa.", &ran, None);
        assert_eq!(rest.todo, ["pinte ela de rosa."]);
        assert!(live.note().contains("Flor desenhada"));
        assert!(live.finish("Abra o Paint e desenhe uma flor.", &ran, None).todo.is_empty());
    }

    #[test]
    fn the_user_can_read_what_was_understood() {
        let mut live = heard("Abra o Paint e desenhe uma flor e");
        assert_eq!(live.checklist(), "… Abra o Paint\n… desenhe uma flor");
        live.done(0, "Aberto");
        assert_eq!(live.checklist(), "✓ Abra o Paint\n… desenhe uma flor");
        assert_eq!(Live::default().checklist(), "");
    }

    #[test]
    fn a_draft_is_prepared_and_still_done_in_full() {
        let mut live = Live::default();
        live.hear(&SteerEvent::draft("escreve um e-mail para o", "escreve um e-mail para o", 0));
        assert_eq!(live.next(&[], None), Next::Think(0));
        assert!(live.is_draft(0));
        live.prepared(0);
        assert_eq!(live.next(&[], None), Next::Nothing);
        assert!(live.thought && !live.has_worked(), "getting ready is not doing");
        assert_eq!(live.finish("Escreve um e-mail para o João.", &[], None).todo.len(), 1);
        // The complete part takes its place and is worked on.
        live.hear(&SteerEvent::part("escreve um e-mail para o João", "escreve um e-mail para o João", 0));
        assert!(!live.is_draft(0));
        assert_eq!(live.next(&[], None), Next::Think(0));
    }

    #[test]
    fn a_question_is_answered_while_a_story_follows() {
        let mut live = heard("Qual é o meu estilo de música favorito? Ontem eu fui na casa da minha avó. Ela fez um bolo.");
        assert_eq!(live.next(&[], None), Next::Think(0));
        live.done(0, "Sertanejo");
        assert_eq!(live.next(&[], None), Next::Nothing, "a story asks for nothing");
        let rest = live.finish("Qual é o meu estilo de música favorito? Ontem eu fui na casa da minha avó. Ela fez um bolo.", &[], None);
        assert!(rest.todo.is_empty() && rest.told.contains("avó"));
    }

    #[test]
    fn a_search_runs_locally_and_a_close_waits_for_the_end() {
        let mut live = heard("Abra a Wikipédia e pesquise sobre cachorros e me conte o que achou");
        let ran = [("open_url", json!({"url": "https://pt.wikipedia.org/"}))];
        assert_eq!(live.next(&ran, None), Next::Local("pesquise sobre cachorros no wikipedia".into()));
        assert_eq!(live.next(&ran, None), Next::Think(2));
        assert_eq!(heard("Fecha a aba e abre o Discord").next(&[], None), Next::Local("abre o discord".into()));

        let mut live = heard("Escreva essa história no bloco de notas. Era uma vez um gato.");
        assert_eq!(live.next(&[], None), Next::Think(0));
        live.hold(0);
        let rest = live.finish("Escreva essa história no bloco de notas. Era uma vez um gato.", &[], None);
        assert_eq!(rest.todo.len(), 2, "the story belongs to the request: {rest:?}");
    }
}

#[cfg(test)]
mod conditions {
    use super::*;

    #[test]
    fn a_condition_is_never_acted_on_without_the_model() {
        for said in [
            "quando o download terminar abre a pasta",
            "quando o download terminar, abre o discord",
            "se o discord estiver aberto, fecha o discord",
            "assim que o vídeo acabar fecha a aba",
            "quando eu falar já, desce a página",
            "se estiver muito alto abaixa o volume",
        ] {
            assert_eq!(follow_up(said, true, None), None, "{said}");
            assert_eq!(crate::local::early_launch(&SteerEvent::voice_final(said, 8), None), None, "{said}");
            assert_eq!(crate::known::answer(said, chrono::Local::now()), None, "{said}");
            assert_eq!(crate::known::plan(said, &[], None), None, "{said}");
            let mut live = Live::default();
            live.hear(&SteerEvent::part(said, said, 0));
            assert!(!matches!(live.next(&[], None), Next::Local(_)), "{said}");
        }
    }
}

