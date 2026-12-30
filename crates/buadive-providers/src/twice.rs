//! The same question once more if the answer takes far longer than usual. Most answers of a model
//! begin after about the same time, but now and then one hangs for many seconds in a busy place.
//! A second question then goes elsewhere and is often answered first. It is sent only when nine
//! of ten answers would have begun, so few questions are asked twice.
use crate::types::TurnDelta;
use anyhow::Result;
use std::collections::{HashMap, VecDeque};
use std::time::Duration;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::time::Instant;

/// Text and thoughts of an answer.
type Answer = Result<(String, String)>;

/// How long each model took to its first word lately, in milliseconds.
#[derive(Default)]
pub(crate) struct Waits(std::sync::Mutex<HashMap<String, VecDeque<u32>>>);

impl Waits {
    pub(crate) fn add(&self, model: &str, wait: Duration) {
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let known = all.entry(model.to_string()).or_default();
        known.push_back(wait.as_millis().min(60_000) as u32);
        if known.len() > 30 { known.pop_front(); }
    }

    /// When an answer of this model is late. `quick`: it is not asked to think for long.
    pub(crate) fn late(&self, model: &str, quick: bool) -> Duration {
        let mut known: Vec<u32> = self.0.lock().unwrap_or_else(|e| e.into_inner()).get(model).map(|w| w.iter().copied().collect()).unwrap_or_default();
        if known.len() < 5 {
            return Duration::from_secs(if quick { 4 } else { 12 });
        }
        known.sort_unstable();
        let nearly_all = known[(known.len() * 9).div_ceil(10) - 1];
        Duration::from_millis((u64::from(nearly_all) * 11 / 10).clamp(1_200, 15_000))
    }
}

fn is_word(delta: &TurnDelta) -> bool {
    matches!(delta, TurnDelta::Text(t) | TurnDelta::Thought(t) if !t.trim().is_empty())
}

/// Asks, and asks again after `late` if there is no word yet. The first one to say something is
/// listened to, and the other one is dropped. `ask` gets whether it is the second time.
/// Also returns the time to the first word.
pub(crate) async fn first_of_two<F: Future<Output = Answer>>(
    ask: impl Fn(UnboundedSender<TurnDelta>, bool) -> F, out: Option<&UnboundedSender<TurnDelta>>, late: Duration,
) -> (Answer, Duration) {
    let begun = Instant::now();
    let pass = |delta: TurnDelta| if let Some(out) = out { let _ = out.send(delta); };
    let (tx, mut words) = unbounded_channel();
    let mut one = Box::pin(ask(tx, false));
    let mut kept = Vec::new();
    let timer = tokio::time::sleep(late);
    tokio::pin!(timer);
    loop {
        tokio::select! {
            biased;
            Some(delta) = words.recv() => {
                let word = is_word(&delta);
                kept.push(delta);
                if word {
                    let wait = begun.elapsed();
                    kept.drain(..).for_each(pass);
                    return (listen(one, words, pass).await, wait);
                }
            }
            answer = &mut one => {
                kept.drain(..).for_each(pass);
                while let Ok(delta) = words.try_recv() { pass(delta); }
                return (answer, begun.elapsed());
            }
            _ = &mut timer => break,
        }
    }
    let (tx, mut others) = unbounded_channel();
    let mut two = Box::pin(ask(tx, true));
    let (mut lost, mut lost_too) = (None, false);
    loop {
        tokio::select! {
            biased;
            Some(delta) = words.recv() => if is_word(&delta) {
                let wait = begun.elapsed();
                pass(TurnDelta::Twice { second: false });
                pass(delta);
                return (listen(one, words, pass).await, wait);
            },
            Some(delta) = others.recv() => if is_word(&delta) {
                let wait = begun.elapsed();
                pass(TurnDelta::Twice { second: true });
                pass(delta);
                return (listen(two, others, pass).await, wait);
            },
            answer = &mut one, if lost.is_none() => match answer {
                // The first problem is the one to tell about.
                Err(e) if lost_too => return (Err(e), begun.elapsed()),
                Err(e) => lost = Some(e),
                // All of it came at once.
                answer => {
                    pass(TurnDelta::Twice { second: false });
                    while let Ok(delta) = words.try_recv() { pass(delta); }
                    return (answer, begun.elapsed());
                }
            },
            answer = &mut two, if !lost_too => match (answer, lost.take()) {
                (Err(_), Some(e)) => return (Err(e), begun.elapsed()),
                (Err(_), None) => lost_too = true,
                (answer, _) => {
                    pass(TurnDelta::Twice { second: true });
                    while let Ok(delta) = others.try_recv() { pass(delta); }
                    return (answer, begun.elapsed());
                }
            },
        }
    }
}

async fn listen<F: Future<Output = Answer> + Unpin>(mut answer: F, mut words: UnboundedReceiver<TurnDelta>, pass: impl Fn(TurnDelta)) -> Answer {
    loop {
        tokio::select! {
            biased;
            Some(delta) = words.recv() => pass(delta),
            whole = &mut answer => {
                while let Ok(delta) = words.try_recv() { pass(delta); }
                return whole;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::anyhow;

    /// The two answers: how long until the first word, and what it says. An empty one fails.
    async fn ask(late: u64, one: (u64, &'static str), two: (u64, &'static str)) -> (Result<String, String>, Vec<String>, u64) {
        let (out, mut said) = unbounded_channel();
        let (answer, wait) = first_of_two(|tx, again| async move {
            let (wait, text) = if again { two } else { one };
            tokio::time::sleep(Duration::from_millis(wait)).await;
            if text.is_empty() { return Err(anyhow!(if again { "second" } else { "first" })); }
            for word in text.split_inclusive(' ') {
                let _ = tx.send(TurnDelta::Text(word.into()));
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            let _ = tx.send(TurnDelta::Read { tokens: 1, known: 0 });
            Ok((text.to_string(), String::new()))
        }, Some(&out), Duration::from_millis(late)).await;
        drop(out);
        let mut words = Vec::new();
        while let Some(delta) = said.recv().await {
            words.push(match delta { TurnDelta::Text(t) | TurnDelta::Thought(t) => t, TurnDelta::Read { .. } => "|".into(), TurnDelta::Twice { second } => format!("twice {second}:") });
        }
        (answer.map(|a| a.0).map_err(|e| e.to_string()), words, wait.as_millis() as u64)
    }

    #[tokio::test(start_paused = true)]
    async fn only_a_late_answer_is_asked_for_twice() {
        assert_eq!(ask(100, (40, "it is here"), (0, "never asked")).await, (Ok("it is here".into()), vec!["it ".into(), "is ".into(), "here".into(), "|".into()], 40));
        // It hangs, and the second one is heard to its end.
        let (answer, words, wait) = ask(100, (5_000, "too late"), (50, "from elsewhere")).await;
        assert_eq!((answer, words.concat(), wait), (Ok("from elsewhere".into()), "twice true:from elsewhere|".into(), 150));
        // The first one speaks up just after all.
        let (answer, words, wait) = ask(100, (120, "just in time"), (50, "from elsewhere")).await;
        assert_eq!((answer, words.concat(), wait), (Ok("just in time".into()), "twice false:just in time|".into(), 120));
    }

    #[tokio::test(start_paused = true)]
    async fn one_of_two_may_fail() {
        assert_eq!(ask(100, (40, ""), (0, "never asked")).await.0, Err("first".into()), "a clear no is not asked again");
        assert_eq!(ask(100, (200, ""), (300, "from elsewhere")).await.0, Ok("from elsewhere".into()));
        assert_eq!(ask(100, (400, "after all"), (20, "")).await.0, Ok("after all".into()));
        assert_eq!(ask(100, (200, ""), (20, "")).await.0, Err("first".into()));
        assert_eq!(ask(100, (200, ""), (300, "")).await.0, Err("first".into()));
    }

    #[test]
    fn late_is_what_nearly_never_happens() {
        let waits = Waits::default();
        assert_eq!((waits.late("m", true), waits.late("m", false)), (Duration::from_secs(4), Duration::from_secs(12)), "nothing known yet");
        for ms in [2_000, 1_900, 2_100, 2_050, 1_950, 2_000, 2_200, 1_800, 2_000, 9_000] { waits.add("m", Duration::from_millis(ms)); }
        assert_eq!(waits.late("m", true), Duration::from_millis(2_420), "one slow answer of ten does not count");
        assert_eq!(waits.late("other", true), Duration::from_secs(4));
        for _ in 0..30 { waits.add("m", Duration::from_millis(300)); }
        assert_eq!(waits.late("m", true), Duration::from_millis(1_200));
    }
}
