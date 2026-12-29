//! Remembers how requests were done, so that the same request runs again at once, without the
//! model, and a similar one starts from the steps that worked. Kept on disk with the other memory.
use buadive_core::speech;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const MAX_RECIPES: usize = 150;
const MAX_STEPS: usize = 10;
const MAX_TEXT: usize = 300;

/// Tools that mean the same on any screen: no numbers of elements, no positions.
const ANYWHERE: &[&str] = &[
    "open_url", "open_app", "open_path", "switch_tab", "window_control", "focus_window", "hotkey", "scroll", "type_text", "click",
    "clipboard_write", "fill_drawing", "wait", "move_notch", "move_reply",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Recipe {
    request: String,
    /// The program in front, unless the first step brings the right one.
    app: String,
    steps: Vec<(String, Value)>,
    summary: String,
    /// The steps alone lead to the result, so the model is not needed.
    exact: bool,
    worked: u32,
}

#[derive(Clone, Default)]
pub(crate) struct Recipes {
    file: Option<PathBuf>,
    list: Arc<Mutex<Option<Vec<Recipe>>>>,
}

/// What was done for the current request, in a form that can run again.
#[derive(Debug, Default)]
pub(crate) struct Trail {
    steps: Vec<(String, Value)>,
    app: String,
    /// Some step only made sense on that screen.
    bound: bool,
}

/// True for steps that need no look at the screen first and destroy nothing.
pub(crate) fn blind(tool: &str, args: &Value) -> bool {
    let placed = ["id", "x", "y", "at", "from_x", "from_id", "one_of", "watch_id", "strokes"].iter().any(|k| !args[*k].is_null());
    let named = tool != "click" || args["name"].as_str().is_some_and(|n| !n.trim().is_empty());
    ANYWHERE.contains(&tool) && !placed && named && crate::guard::check(tool, args, "", false, None) == crate::guard::Verdict::Go
}

/// Words that point at something on the screen or in the conversation.
fn points(words: &[String]) -> bool {
    words.iter().any(|w| {
        matches!(w.as_str(), "isso" | "isto" | "esse" | "essa" | "este" | "esta" | "aquele" | "aquela" | "ele" | "ela" | "eles" | "elas" | "ali" | "aqui" | "la"
            | "dele" | "dela" | "nele" | "nela" | "desse" | "dessa" | "nesse" | "nessa" | "outro" | "outra" | "novo" | "mais" | "ultimo" | "ultima" | "anterior"
            | "primeiro" | "primeira" | "segundo" | "segunda" | "this" | "that" | "it" | "hoje" | "agora" | "ontem" | "amanha" | "sim" | "nao")
    })
}

fn plain(text: &str) -> Vec<String> {
    const SMALL: &[&str] = &["o", "a", "os", "as", "um", "uma", "de", "do", "da", "no", "na", "em", "e", "por", "favor", "pra", "para", "mim", "jarvis", "voce", "pode", "bua", "dive"];
    let fold = |c: char| match c { 'á' | 'à' | 'â' | 'ã' => 'a', 'é' | 'ê' => 'e', 'í' => 'i', 'ó' | 'ô' | 'õ' => 'o', 'ú' | 'ü' => 'u', 'ç' => 'c', c => c };
    text.to_lowercase().chars().map(fold).collect::<String>()
        .split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !SMALL.contains(w)).map(str::to_owned).collect()
}

/// Share of the words that both requests have.
fn likeness(a: &[String], b: &[String]) -> f32 {
    let common = a.iter().filter(|w| b.contains(w)).count() as f32;
    common / a.len().max(b.len()).max(1) as f32
}

impl Trail {
    /// `name` is the text of the element that an id stood for.
    pub(crate) fn add(&mut self, tool: &str, args: &Value, name: Option<&str>, app: &str) {
        if matches!(tool, "done" | "inspect" | "screenshot" | "list_windows" | "list_apps" | "memory_search" | "memory_read" | "listen") {
            return;
        }
        if self.steps.is_empty() {
            self.app = app.to_ascii_lowercase();
        }
        let mut args = args.clone();
        if let (Some(all), Some(name)) = (args.as_object_mut(), name.filter(|n| !n.trim().is_empty())) {
            if all.remove("id").is_some() {
                all.insert("name".into(), json!(name));
            }
        }
        self.bound |= !blind(tool, &args);
        self.steps.push((tool.to_string(), args));
    }

    pub(crate) fn failed(&mut self) {
        self.bound = true;
    }
}

impl Recipes {
    pub(crate) fn in_dir(root: &std::path::Path) -> Self {
        Self { file: Some(root.join("recipes.json")), list: Default::default() }
    }

    fn with<T>(&self, body: impl FnOnce(&mut Vec<Recipe>) -> T) -> T {
        let mut list = self.list.lock().unwrap_or_else(|e| e.into_inner());
        body(list.get_or_insert_with(|| {
            self.file.as_ref().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
        }))
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        let Ok(text) = self.with(|l| serde_json::to_vec(l)) else { return };
        let fresh = file.with_extension("json.new");
        if std::fs::write(&fresh, text).is_ok() {
            let _ = std::fs::rename(&fresh, file);
        }
    }

    /// Call after a request succeeded.
    pub(crate) fn learn(&self, request: &str, trail: Trail, summary: &str) {
        let words = plain(request);
        let private = ["senha", "password", "token", "cartao", "cpf"].iter().any(|w| words.iter().any(|x| x == w));
        let too_long = trail.steps.iter().any(|(_, a)| a["text"].as_str().is_some_and(|t| t.chars().count() > MAX_TEXT));
        if words.len() < 2 || trail.steps.is_empty() || trail.steps.len() > MAX_STEPS || private || too_long {
            return;
        }
        // Text that the model made up must be new each time. Text from the request is the same.
        let said = request.to_lowercase();
        let made_up = trail.steps.iter().any(|(_, a)| a["text"].as_str().is_some_and(|t| !said.contains(&t.trim().to_lowercase())));
        // "Qual…?" has another answer each time.
        let asks = request.contains('?') || speech::parts(request).iter().any(|p| plain(&p.text).first().is_some_and(|w| matches!(w.as_str(), "qual" | "quais" | "quem" | "quando" | "onde" | "como" | "quanto" | "que")));
        let exact = !trail.bound && !made_up && !asks && !points(&words);
        self.with(|list| {
            let worked = list.iter().position(|r| plain(&r.request) == words).map_or(0, |i| list.remove(i).worked);
            list.push(Recipe { request: request.trim().into(), app: trail.app, steps: trail.steps, summary: summary.chars().take(200).collect(), exact, worked: worked + 1 });
            if list.len() > MAX_RECIPES {
                let weakest = (0..list.len() - 1).min_by_key(|&i| (list[i].worked, i)).unwrap_or(0);
                list.remove(weakest);
            }
        });
        self.save();
    }

    /// The whole plan for a request that was done the same way before, as the model would write it.
    pub(crate) fn replay(&self, request: &str, app: &str) -> Option<String> {
        let words = plain(request);
        self.with(|list| {
            let r = list.iter().rev().find(|r| r.exact && plain(&r.request) == words)?;
            let goes_there = matches!(r.steps[0].0.as_str(), "open_url" | "open_app" | "open_path" | "switch_tab" | "focus_window" | "window_control");
            if !goes_there && r.app != app.to_ascii_lowercase() {
                return None;
            }
            let mut steps: Vec<Value> = r.steps.iter().map(|(tool, args)| json!({"tool": tool, "args": args})).collect();
            steps.push(json!({"tool": "done", "args": {"summary": r.summary}}));
            Some(json!({"steps": steps}).to_string())
        })
    }

    /// Steps that worked for the most similar requests, for the prompt.
    pub(crate) fn hint(&self, request: &str) -> Option<String> {
        let words = plain(request);
        let mut close: Vec<(f32, String)> = self.with(|list| {
            list.iter().filter_map(|r| {
                let score = likeness(&words, &plain(&r.request));
                (score >= 0.5).then(|| {
                    let steps: Vec<String> = r.steps.iter().take(6).map(|(t, a)| {
                        let args: String = a.to_string().chars().take(140).collect();
                        format!("{t} {args}")
                    }).collect();
                    (score, format!("- \"{}\": {}", r.request, steps.join(" → ")))
                })
            }).collect()
        });
        close.sort_by(|a, b| b.0.total_cmp(&a.0));
        close.truncate(2);
        (!close.is_empty()).then(|| format!(
            "[THIS WORKED BEFORE for similar requests. Reuse the way, not old positions or ids]:\n{}\n",
            close.into_iter().map(|(_, l)| l).collect::<Vec<_>>().join("\n")
        ))
    }

    /// The user was not happy, or a repeated plan failed.
    pub(crate) fn forget(&self, request: Option<&str>) {
        let words = request.map(plain);
        let gone = self.with(|list| {
            let at = match &words {
                Some(words) => list.iter().position(|r| plain(&r.request) == *words),
                None => list.len().checked_sub(1),
            };
            at.map(|i| list.remove(i)).is_some()
        });
        if gone {
            self.save();
        }
    }
}

/// "Não era isso", "desfaz": the last way of doing it was wrong.
pub(crate) fn is_complaint(text: &str) -> bool {
    let text = text.trim().to_lowercase();
    ["não era isso", "não foi isso", "não é isso", "tá errado", "está errado", "ficou errado", "errado", "desfaz", "desfaça", "não funcionou", "não deu certo", "that's wrong", "undo"]
        .iter().any(|s| text.starts_with(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trail(steps: &[(&str, Value)]) -> Trail {
        let mut t = Trail::default();
        for (tool, args) in steps {
            t.add(tool, args, None, "brave.exe");
        }
        t
    }

    #[test]
    fn the_same_request_runs_again_without_the_model() {
        let dir = std::env::temp_dir().join(format!("bua-recipes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let recipes = Recipes::in_dir(&dir);
        recipes.learn("Abre meus vídeos curtidos no YouTube", trail(&[("open_url", json!({"url": "https://www.youtube.com/playlist?list=LL"}))]), "Aberto.");
        // Another start of the program reads them from the disk.
        let again = Recipes::in_dir(&dir);
        let plan = again.replay("Jarvis, abre os meus vídeos curtidos no YouTube, por favor.", "notepad.exe").unwrap();
        assert!(plan.contains("list=LL") && plan.contains("\"done\""), "{plan}");
        assert!(again.replay("abre meus vídeos no YouTube", "brave.exe").is_none());
        assert!(again.hint("abre meus vídeos salvos no YouTube").unwrap().contains("list=LL"));
        assert!(again.hint("que horas são").is_none());
        again.forget(Some("abre meus vídeos curtidos no youtube"));
        assert!(Recipes::in_dir(&dir).replay("Abre meus vídeos curtidos no YouTube", "").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_plans_that_mean_the_same_again_are_repeated() {
        let recipes = Recipes::default();
        let url = ("open_url", json!({"url": "https://x.com/a"}));
        for (request, steps) in [
            ("abre isso no navegador", vec![url.clone()]),
            ("qual a previsão do tempo?", vec![url.clone()]),
            ("clica no botão azul", vec![("click", json!({"x": 10, "y": 20}))]),
            ("escreve um poema no word", vec![("type_text", json!({"text": "Rosas são vermelhas"}))]),
            ("fecha o paint rápido", vec![("window_control", json!({"action": "close"}))]),
        ] {
            recipes.learn(request, trail(&steps), "ok");
            assert!(recipes.replay(request, "brave.exe").is_none(), "{request}");
        }
        // Steps inside a program count only while it is in front, and names replace ids.
        let mut t = Trail::default();
        t.add("click", &json!({"id": "e5"}), Some("Playlists"), "Spotify.exe");
        recipes.learn("mostra minhas playlists", t, "ok");
        assert!(recipes.replay("mostra minhas playlists", "notepad.exe").is_none());
        assert!(recipes.replay("mostra minhas playlists", "spotify.exe").unwrap().contains("\"name\":\"Playlists\""));
        recipes.learn("minha senha do banco", trail(&[url]), "ok");
        assert!(recipes.hint("minha senha do banco").is_none());
        assert!(is_complaint("Não era isso que eu pedi") && !is_complaint("não salve"));
        for i in 0..400 {
            recipes.learn(&format!("abre o site numero{i} teste{i}"), trail(&[("open_url", json!({"url": "https://a.b"}))]), "ok");
        }
        assert_eq!(recipes.with(|l| l.len()), MAX_RECIPES);
    }
}
