//! "Me avisa em 10 minutos pra tirar o bolo", "coloca um timer de meia hora", "me lembra às 15h30 da
//! reunião". Kept in a small file, so that a reminder outlives a restart of the program.
use buadive_core::portuguese::fold;
use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveTime, TimeDelta};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Reminder {
    pub due: DateTime<Local>,
    pub text: String,
    /// In how many days it comes again. 0 is once.
    #[serde(default)]
    pub every: u32,
}

fn words(text: &str) -> Vec<String> {
    fold(&text.to_lowercase()).split(|c: char| !c.is_alphanumeric() && c != ':').filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

fn number(w: &str) -> Option<i64> {
    const ONES: &[&str] = &["zero", "um", "dois", "tres", "quatro", "cinco", "seis", "sete", "oito", "nove", "dez", "onze", "doze", "treze", "quatorze", "quinze", "dezesseis", "dezessete", "dezoito", "dezenove"];
    const TENS: &[&str] = &["vinte", "trinta", "quarenta", "cinquenta", "sessenta", "setenta", "oitenta", "noventa"];
    match w {
        "uma" => Some(1),
        "duas" => Some(2),
        "catorze" => Some(14),
        _ => w.parse().ok().or_else(|| ONES.iter().position(|o| *o == w).map(|n| n as i64)).or_else(|| TENS.iter().position(|t| *t == w).map(|n| 20 + 10 * n as i64)),
    }
}

/// "Vinte e cinco": the number and how many words it takes.
fn count(w: &[String]) -> Option<(i64, usize)> {
    let first = number(w.first()?)?;
    if first >= 20 && first % 10 == 0 && w.first()?.parse::<i64>().is_err() && w.get(1).is_some_and(|e| e == "e") {
        if let Some(one) = w.get(2).and_then(|o| number(o)).filter(|n| (1..10).contains(n)) { return Some((first + one, 3)); }
    }
    Some((first, 1))
}

/// "10 minutos", "meia hora", "uma hora e meia", "1 hora e 20 minutos", in seconds, and its words.
fn span(w: &[String]) -> Option<(i64, usize)> {
    let is = |i: usize, s: &str| w.get(i).is_some_and(|x| x == s);
    if is(0, "meia") && is(1, "hora") { return Some((1800, 2)); }
    // "10min", "30s" and "2h" stand together.
    let joined = |x: &str| -> Option<i64> {
        let cut = x.find(|c: char| !c.is_ascii_digit()).filter(|c| *c > 0)?;
        let n: i64 = x[..cut].parse().ok()?;
        Some(n * unit(&x[cut..])?)
    };
    let (mut total, mut at) = if let Some(secs) = w.first().and_then(|x| joined(x)) { (secs, 1) } else {
        let (n, used) = count(w)?;
        (n * unit(w.get(used)?)?, used + 1)
    };
    let last = total;
    if is(at, "e") {
        if is(at + 1, "meia") || is(at + 1, "meio") {
            total += if last % 3600 == 0 { 1800 } else { 30 };
            at += 2;
        } else if let Some((more, used)) = span(&w[at + 1..]).filter(|(more, _)| *more < last) {
            total += more;
            at += 1 + used;
        }
    }
    Some((total, at))
}

fn unit(w: &str) -> Option<i64> {
    Some(match w {
        "segundo" | "segundos" | "s" | "seg" => 1,
        "minuto" | "minutos" | "min" | "minutinhos" | "minutinho" => 60,
        "hora" | "horas" | "h" => 3600,
        _ => return None,
    })
}

/// "15h30", "15:30", "15 horas", "3 e meia", "meio dia": the time of day and its words.
fn clock(w: &[String]) -> Option<(NaiveTime, usize)> {
    let is = |i: usize, s: &str| w.get(i).is_some_and(|x| x == s);
    if is(0, "meio") && is(1, "dia") { return Some((NaiveTime::from_hms_opt(12, 0, 0)?, 2)); }
    if is(0, "meia") && is(1, "noite") { return Some((NaiveTime::from_hms_opt(0, 0, 0)?, 2)); }
    let first = w.first()?;
    let (hour, minute, mut at) = if let Some((h, m)) = first.split_once(['h', ':']).filter(|(h, _)| h.parse::<u32>().is_ok()) {
        (h.parse().ok()?, if m.is_empty() { 0 } else { m.parse().ok()? }, 1)
    } else {
        let (h, mut at) = count(w)?;
        if is(at, "horas") || is(at, "hora") || is(at, "h") { at += 1; }
        let mut minute = 0;
        if is(at, "e") {
            if is(at + 1, "meia") { (minute, at) = (30, at + 2); }
            else if let Some((m, used)) = count(&w[at + 1..]).filter(|(m, _)| (1..60).contains(m)) { (minute, at) = (m as u32, at + 1 + used); if is(at, "minutos") { at += 1; } }
        }
        (u32::try_from(h).ok()?, minute, at)
    };
    let mut hour: u32 = hour;
    if is(at, "da") || is(at, "de") {
        if is(at + 1, "tarde") || is(at + 1, "noite") { if hour < 12 { hour += 12; } at += 2; }
        else if is(at + 1, "manha") || is(at + 1, "madrugada") { at += 2; }
    }
    Some((NaiveTime::from_hms_opt(hour, minute, 0)?, at))
}

/// The day that the words name, how often, and which words that were.
fn day_said(plain: &[String], today: NaiveDate) -> (Option<NaiveDate>, u32, Vec<bool>) {
    let mut used = vec![false; plain.len()];
    let (mut day, mut every) = (None, 0);
    let is = |i: usize, all: &[&str]| plain.get(i).is_some_and(|w| all.contains(&w.as_str()));
    // "Segunda-feira" arrives as one word.
    let week = |i: usize| ["segunda", "terca", "quarta", "quinta", "sexta", "sabado", "domingo"].iter().position(|d| plain.get(i).is_some_and(|w| w.strip_suffix("feira").unwrap_or(w) == *d));
    let mut i = 0;
    while i < plain.len() {
        let mut to = i;
        if is(i, &["depois"]) && is(i + 1, &["de"]) && is(i + 2, &["amanha"]) {
            (day, to) = (today.checked_add_days(chrono::Days::new(2)), i + 3);
        } else if is(i, &["amanha"]) {
            (day, to) = (today.succ_opt(), i + 1);
        } else if is(i, &["todo", "toda"]) && is(i + 1, &["dia"]) || is(i, &["todos"]) && is(i + 1, &["os"]) && is(i + 2, &["dias"]) {
            (every, to) = (1, i + if is(i, &["todos"]) { 3 } else { 2 });
        } else {
            let lead = usize::from(is(i, &["na", "no", "toda", "todo", "essa", "esta", "nesta", "nessa", "proxima", "proximo"]));
            if let Some(d) = week(i + lead) {
                let mut end = i + lead + 1;
                let fair = is(end, &["feira"]);
                end += usize::from(fair);
                let fair = fair || plain[i + lead].ends_with("feira");
                // "A segunda parte" is no day.
                if lead > 0 || fair || is(end, &["as", "a", "que"]) {
                    if is(end, &["que"]) && is(end + 1, &["vem"]) { end += 2; }
                    let ahead = (d as i64 + 7 - i64::from(today.weekday().num_days_from_monday())) % 7;
                    day = today.checked_add_days(chrono::Days::new(if ahead == 0 { 7 } else { ahead as u64 }));
                    if is(i, &["toda", "todo"]) { every = 7; }
                    to = end;
                }
            } else if is(i, &["dia"]) {
                if let Some((n, len)) = count(&plain[i + 1..]).filter(|(n, _)| (1..=31).contains(n)) {
                    let mut date = today;
                    for _ in 0..63 {
                        let Some(next) = date.succ_opt() else { break };
                        date = next;
                        if date.day() == n as u32 { break; }
                    }
                    (day, to) = (Some(date), i + 1 + len);
                }
            }
        }
        if to > i {
            used[i..to].iter_mut().for_each(|u| *u = true);
            i = to;
        } else { i += 1; }
    }
    (day, every, used)
}

/// What the words ask to be reminded of, and when. Without a time there is nothing to set.
pub(crate) fn wanted(ask: &str, now: DateTime<Local>) -> Option<Reminder> {
    let said: Vec<&str> = ask.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).collect();
    let mut plain: Vec<String> = Vec::new();
    // One word each, so that the user's own words can be taken back out.
    for w in &said { plain.push(words(w).concat()); }
    let is = |i: usize, all: &[&str]| plain.get(i).is_some_and(|w| all.contains(&w.as_str()));
    let mut at = 0;
    while is(at, &["jarvis", "por", "favor", "pode", "voce", "agora", "e", "ai", "ei"]) { at += 1; }
    let timer = |i: usize| is(i, &["timer", "temporizador", "cronometro", "alarme", "lembrete", "despertador"]);
    let asks = if is(at, &["me"]) && is(at + 1, &["avisa", "avise", "lembra", "lembre", "chama", "chame", "acorda", "acorde", "avisar", "lembrar"]) { at += 2; true }
        else if is(at, &["coloca", "coloque", "bota", "bote", "poe", "cria", "crie", "marca", "marque", "faz", "programa", "liga", "ativa", "inicia", "comeca"]) && (timer(at + 1) || is(at + 1, &["um", "o", "uma"]) && timer(at + 2)) { at += if timer(at + 1) { 2 } else { 3 }; true }
        else if timer(at) { at += 1; true }
        else { false };
    if !asks { return None; }
    let alarm = plain[..at].iter().any(|w| matches!(w.as_str(), "alarme" | "despertador"));
    let from = at;
    // The day may stand anywhere. What names it is no part of what to be reminded of.
    let (day, every, used) = day_said(&plain[from..], now.date_naive());
    let said: Vec<&str> = said[from..].iter().zip(&used).filter(|(_, u)| !**u).map(|(w, _)| *w).collect();
    let plain: Vec<String> = plain[from..].iter().zip(&used).filter(|(_, u)| !**u).map(|(w, _)| w.clone()).collect();
    // The time may stand before or after what it is about.
    let (mut due, mut cut) = (None, (0, 0));
    for i in 0..plain.len() {
        let rest = &plain[i..];
        let lead = |all: &[&[&str]]| all.iter().find(|l| rest.len() > l.len() && rest.iter().zip(l.iter()).all(|(a, b)| a == b)).map(|l| l.len());
        // "Alarme para 7 horas" is a time of day, not seven hours from now.
        let for_clock = alarm && matches!(rest[0].as_str(), "para" | "pra");
        if day.is_none() && every == 0 && !for_clock {
            if let Some(n) = lead(&[&["daqui", "a"], &["daqui"], &["dentro", "de"], &["em"], &["de"], &["por"], &["pra"], &["para"], &["depois", "de"]]) {
                if let Some((secs, used)) = span(&rest[n..]) { due = Some(now + TimeDelta::seconds(secs)); cut = (i, i + n + used); break; }
            }
        }
        if rest.first().is_some_and(|w| matches!(w.as_str(), "as" | "a" | "ao" | "quando") || for_clock) {
            let mut k = 1;
            while rest.get(k).is_some_and(|w| matches!(w.as_str(), "for" | "der" | "forem" | "derem" | "as" | "a")) { k += 1; }
            if let Some((time, used)) = rest.get(k..).and_then(clock) {
                let on = |d: NaiveDate| d.and_time(time).and_local_timezone(Local).earliest();
                let mut at_time = on(day.unwrap_or(now.date_naive()))?;
                // "Às 3" in the afternoon means the next three o'clock.
                if day.is_none() && at_time <= now && time < NaiveTime::from_hms_opt(12, 0, 0)? && every == 0 && !alarm {
                    let later = at_time + TimeDelta::hours(12);
                    if later > now { at_time = later; }
                }
                if at_time <= now { at_time = on(at_time.date_naive().succ_opt()?)?; }
                due = Some(at_time);
                cut = (i, i + k + used);
                break;
            }
        }
    }
    let due = due.filter(|d| *d > now && *d - now <= TimeDelta::days(62))?;
    let mut about: Vec<&str> = said[..cut.0].iter().chain(&said[cut.1.min(said.len())..]).copied().collect();
    while about.first().is_some_and(|w| matches!(words(w).concat().as_str(), "de" | "da" | "do" | "que" | "pra" | "para" | "sobre" | "e")) && about.len() > 1 { about.remove(0); }
    let text = about.join(" ").trim_matches(['.', ',', '!', '?', ' ']).to_string();
    let text = if matches!(words(&text).join(" ").as_str(), "" | "por favor" | "de" | "que" | "para" | "pra") { "O tempo acabou.".to_string() } else {
        let mut letters = text.chars();
        letters.next().map(|c| c.to_uppercase().chain(letters).collect()).unwrap_or_default()
    };
    Some(Reminder { due, text, every })
}

/// "Cancela o timer", "tira os lembretes". What comes back are the words that pick some of them,
/// none of them for all.
pub(crate) fn cancels(ask: &str) -> Option<Vec<String>> {
    let words = words(ask);
    const THINGS: &[&str] = &["timer", "timers", "temporizador", "lembrete", "lembretes", "alarme", "alarmes", "despertador"];
    if words.len() > 9 { return None; }
    let plain: Vec<&str> = words.iter().map(String::as_str).skip_while(|w| matches!(*w, "jarvis" | "por" | "favor" | "pode" | "voce" | "agora" | "e" | "ai")).collect();
    let verb = plain.iter().position(|w| matches!(*w, "cancela" | "cancele" | "tira" | "tire" | "apaga" | "apague" | "remove" | "desliga" | "desligue"))
        // "Para dez minutos" is no order to stop.
        .or_else(|| matches!(plain.first(), Some(&("para" | "pare"))).then_some(0))?;
    let thing = plain.iter().position(|w| THINGS.contains(w))?;
    if thing < verb { return None; }
    Some(plain[thing + 1..].iter().filter(|w| !matches!(**w, "de" | "da" | "do" | "das" | "dos" | "que" | "pra" | "para" | "o" | "a" | "por" | "favor" | "agora" | "todos" | "tudo")).map(|w| w.to_string()).collect())
}

/// "em 10 minutos", "às 15:30", "amanhã às 9:00".
pub(crate) fn when(due: DateTime<Local>, now: DateTime<Local>) -> String {
    let secs = (due - now).num_seconds() + 1;
    if secs < 60 { return format!("em {} segundos", secs.max(1)); }
    let minutes = (secs + 20) / 60;
    if minutes < 60 { return format!("em {minutes} minuto{}", if minutes == 1 { "" } else { "s" }); }
    let day = match (due.date_naive() - now.date_naive()).num_days() {
        0 => String::new(),
        1 => "amanhã ".to_string(),
        _ => format!("no dia {} ", due.format("%d/%m")),
    };
    format!("{day}às {}", due.format("%H:%M"))
}

struct Store {
    file: PathBuf,
    all: Vec<Reminder>,
    /// Goes up with every change, so that a timer that was taken back stays silent.
    round: u64,
}

fn store() -> &'static Mutex<Option<Store>> {
    static STORE: OnceLock<Mutex<Option<Store>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(None))
}

/// Called once with the folder of the memory. What came due while the program was closed is told now.
pub(crate) fn open(folder: &std::path::Path) {
    let file = folder.join("reminders.json");
    let all: Vec<Reminder> = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let mut slot = store().lock().unwrap_or_else(|e| e.into_inner());
    if slot.is_some() { return; }
    *slot = Some(Store { file, all, round: 0 });
    drop(slot);
    arm();
}

fn save(store: &Store) {
    if let Ok(text) = serde_json::to_vec_pretty(&store.all) { let _ = std::fs::write(&store.file, text); }
}

pub(crate) fn add(one: Reminder) {
    if let Some(s) = store().lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        s.all.push(one);
        s.all.sort_by_key(|r| r.due);
        save(s);
    }
    arm();
}

pub(crate) fn to_come() -> usize {
    store().lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(0, |s| s.all.len())
}

/// How many were taken back. With words, only those that are about them.
pub(crate) fn clear(about: &[String]) -> usize {
    let mut slot = store().lock().unwrap_or_else(|e| e.into_inner());
    slot.as_mut().map_or(0, |s| {
        let n = s.all.len();
        s.all.retain(|r| { let text = words(&r.text); !about.iter().all(|w| text.contains(w)) });
        let gone = n - s.all.len();
        s.round += 1;
        save(s);
        gone
    })
}

/// Waits for the next one, on a thread of its own that sleeps until then.
fn arm() {
    let (round, due) = {
        let mut slot = store().lock().unwrap_or_else(|e| e.into_inner());
        let Some(s) = slot.as_mut() else { return };
        s.round += 1;
        let Some(first) = s.all.first() else { return };
        (s.round, first.due)
    };
    let _ = std::thread::Builder::new().name("buadive-reminder".into()).spawn(move || {
        loop {
            let left = (due - Local::now()).num_milliseconds();
            if left <= 0 { break; }
            // In short steps, because a notebook that slept has another idea of the time.
            std::thread::sleep(std::time::Duration::from_millis(left.min(15_000) as u64));
        }
        let mine = {
            let mut slot = store().lock().unwrap_or_else(|e| e.into_inner());
            let Some(s) = slot.as_mut().filter(|s| s.round == round) else { return };
            let now = Local::now();
            let (over, left): (Vec<Reminder>, Vec<Reminder>) = std::mem::take(&mut s.all).into_iter().partition(|r| r.due <= now);
            s.all = left;
            // What comes every day or week goes on.
            for one in over.iter().filter(|r| r.every > 0) {
                let mut again = one.clone();
                while again.due <= now { again.due += TimeDelta::days(i64::from(one.every)); }
                s.all.push(again);
            }
            s.all.sort_by_key(|r| r.due);
            save(s);
            over
        };
        arm();
        if mine.is_empty() { return; }
        let late = |r: &Reminder| if Local::now() - r.due > TimeDelta::minutes(2) { format!(" (era para {})", r.due.format("%H:%M")) } else { String::new() };
        buadive_cursor::reply::say(&mine.iter().map(|r| format!("⏰ {}{}", r.text, late(r))).collect::<Vec<_>>().join("\n"));
        buadive_cursor::power::chime();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn times_are_understood_as_people_say_them() {
        let now = Local.with_ymd_and_hms(2026, 12, 30, 14, 0, 0).unwrap();
        for (ask, minutes, text) in [
            ("Me avisa em 10 minutos pra tirar o bolo", 10.0, "Tirar o bolo"), ("Me lembra de ligar pro João daqui a meia hora", 30.0, "Ligar pro João"), ("Coloca um timer de 5 minutos.", 5.0, "O tempo acabou."),
            ("me avisa daqui a uma hora e meia que a reunião vai começar", 90.0, "A reunião vai começar"), ("Jarvis, me lembre em vinte e cinco minutos de beber água", 25.0, "Beber água"),
            ("Timer de 30 segundos", 0.5, "O tempo acabou."), ("Coloca um alarme às 15h30", 90.0, "O tempo acabou."), ("Me lembra às 15:30 da consulta", 90.0, "Consulta"),
            ("Me lembra às 3 da tarde de tomar café", 60.0, "Tomar café"), ("Me avisa às 3 e meia", 90.0, "O tempo acabou."), ("me lembra amanhã às 9 horas da prova", 19.0 * 60.0, "Prova"),
            ("Me avisa em 1 hora e 20 minutos", 80.0, "O tempo acabou."), ("Me acorda em 10min", 10.0, "O tempo acabou."), ("me avisa quando for 18 horas", 240.0, "O tempo acabou."), ("Me lembra à meia noite de desligar tudo", 600.0, "Desligar tudo"),
        ] {
            let got = wanted(ask, now).unwrap_or_else(|| panic!("{ask}"));
            assert_eq!(((got.due - now).num_seconds() as f64 / 60.0, got.text.as_str()), (minutes, text), "{ask}");
        }
        for ask in ["Me avisa quando terminar", "Me lembra do que eu pedi", "Abre o timer", "Espera 10 minutos", "Me avisa", "Coloca um vídeo de 10 minutos", "Me lembra da reunião"] {
            assert_eq!(wanted(ask, now), None, "{ask}");
        }
        assert_eq!(cancels("Cancela o timer"), Some(vec![]));
        assert_eq!(cancels("apaga os lembretes"), Some(vec![]));
        assert_eq!(cancels("Cancela o lembrete da consulta"), Some(vec!["consulta".to_string()]));
        for no in ["Coloca um timer", "Cancela o run 31", "Coloca um timer para 10 minutos", "Timer para dez minutos", "Marca um lembrete para amanhã às 9"] { assert_eq!(cancels(no), None, "{no}"); }
        // 30/12/2026 is a Wednesday.
        for (ask, due, every, text) in [
            ("Me lembra segunda-feira às 9 da reunião", "2027-01-04 09:00", 0, "Reunião"), ("Me lembra todo dia às 8 de tomar o remédio", "2026-12-31 08:00", 1, "Tomar o remédio"),
            ("Me lembra depois de amanhã às 9", "2027-01-01 09:00", 0, "O tempo acabou."), ("Coloca um alarme para 7 horas", "2026-12-31 07:00", 0, "O tempo acabou."),
            ("Me lembra dia 5 às 10 de pagar o aluguel", "2027-01-05 10:00", 0, "Pagar o aluguel"), ("Coloca um timer para 10 minutos", "2026-12-30 14:10", 0, "O tempo acabou."),
            ("Me lembra toda sexta às 18 de enviar o relatório", "2027-01-01 18:00", 7, "Enviar o relatório"), ("Me lembra às 16 de ver a segunda parte", "2026-12-30 16:00", 0, "Ver a segunda parte"),
        ] {
            let got = wanted(ask, now).unwrap_or_else(|| panic!("{ask}"));
            assert_eq!((got.due.format("%Y-%m-%d %H:%M").to_string().as_str(), got.every, got.text.as_str()), (due, every, text), "{ask}");
        }
        assert_eq!(when(now + TimeDelta::minutes(10), now), "em 10 minutos");
        assert_eq!(when(now + TimeDelta::minutes(90), now), "às 15:30");
        assert_eq!(when(now + TimeDelta::hours(19), now), "amanhã às 09:00");
        assert_eq!(when(now + TimeDelta::seconds(30), now), "em 31 segundos");
    }
}
