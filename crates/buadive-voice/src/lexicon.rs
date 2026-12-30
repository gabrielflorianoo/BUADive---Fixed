//! Word knowledge used to pick between acoustically similar Portuguese transcripts.
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// Command verbs. Favored only where a command can start.
const VERBS: &str = "abra abre abrir feche fecha fechar escreva escreve escrever digite digita \
pesquise pesquisa procure procura busque busca clique clica role rola desça desce suba sobe volte \
volta avance avança copie copia cole cola corte recorte recorta selecione seleciona apague apaga \
delete deleta salve salva crie cria mande manda envie envia responda responde pare pause pausa \
cancele cancela continue continua aumente aumenta diminua diminui coloque coloca toque toca tire \
tira mostre mostra leia explique explica resuma resume traduza traduz baixe baixa instale instala \
desinstale desinstala desligue desliga reinicie reinicia minimize minimiza maximize maximiza mova \
arraste arrasta entre entra vá vai acesse acessa troque troca mude muda ligue liga desative \
desativa ative ativa faça faz agende agenda marque marca curta compartilhe compartilha confirme \
confirma pergunte pergunta adicione adiciona remova remove renomeie renomeia assista ouça veja";

/// Names the acoustic model rarely saw in training, with their usual spelling.
const NAMES: &str = "Google Chrome YouTube WhatsApp Discord Spotify Gmail GitHub Instagram \
Facebook Telegram Firefox Edge Opera Brave Windows Word Excel PowerPoint Outlook Teams OneDrive \
Notepad Paint Photoshop Blender Figma Canva Netflix Twitch Steam Minecraft Roblox Studio Visual \
Code Python ChatGPT Claude Gemini Codex Cursor Notion Obsidian Trello LinkedIn Twitter TikTok \
Reddit Amazon VLC OBS Zoom Skype CapCut Premiere Excalidraw Bluetooth Wi-Fi ChatWoot Wikipedia \
IA AI API LLM GPT prompt token bug deploy commit branch backend frontend pipeline script servidor Rust Java JavaScript TypeScript Python Node React Docker Linux Copilot DeepSeek OpenCode MCP Latest Trending Settings Subscribe Releases Shorts Download Login Explorer BUA Dive Jarvis OpenAI Anthropic eBay Shopee OLX Mercado Livre AliExpress Webmotors";

/// Portuguese and borrowed words common in desktop commands.
const DESKTOP: &str = "download downloads desktop print link site mouse e-mail email login online \
offline screenshot notebook calculadora navegador gerenciador tarefas configurações painel terminal \
bloco notas pasta janela aba tela página botão arquivo volume brilho";

/// A command can follow these words in the middle of a sentence.
const JOINERS: [&str; 7] = ["e", "depois", "então", "agora", "favor", "também", "aí"];

/// Real words that can only be a misheard app name right after an article.
const AFTER_ARTICLE: [(&str, &str); 3] = [("discorde", "Discord"), ("discordo", "Discord"), ("crome", "Chrome")];

const NAME_BONUS: f32 = 1.6;
const VERB_BONUS: f32 = 1.4;
const SCREEN_BONUS: f32 = 1.0;
const FREQUENCY: f32 = 0.7;
const UNKNOWN: f32 = 6.0;
const WORD: f32 = 1.2;

fn frequencies() -> &'static HashMap<&'static str, f32> {
    static TABLE: OnceLock<HashMap<&'static str, f32>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = HashMap::with_capacity(52_000);
        for line in include_str!("../data/pt-lexicon.txt").lines() {
            let mut words = line.split(' ');
            let zipf = words.next().and_then(|z| z.parse::<f32>().ok()).unwrap_or(0.0) / 10.0;
            table.extend(words.map(|w| (w, zipf)));
        }
        table
    })
}

#[derive(Default)]
struct Prefixes {
    full: HashSet<String>,
    part: HashSet<String>,
}

impl Prefixes {
    fn add(&mut self, word: &str) {
        let word = word.to_lowercase();
        for (i, _) in word.char_indices().skip(1) {
            self.part.insert(word[..i].to_owned());
        }
        self.part.insert(word.clone());
        self.full.insert(word);
    }

    fn bonus(&self, word: &str, complete: bool, per_letter: f32) -> f32 {
        let hit = if complete { self.full.contains(word) } else { self.part.contains(word) };
        if hit { per_letter * word.chars().count() as f32 } else { 0.0 }
    }
}

/// Fixed command words plus whatever is installed and visible right now.
pub struct Vocabulary {
    verbs: Prefixes,
    names: Prefixes,
    screen: Prefixes,
    /// Spelling and phonetic form used to repair words that do not exist.
    spellings: Vec<(String, String)>,
}

impl Vocabulary {
    pub fn new<'a>(
        apps: impl IntoIterator<Item = &'a str>,
        labels: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        let mut vocab = Self {
            verbs: Prefixes::default(),
            names: Prefixes::default(),
            screen: Prefixes::default(),
            spellings: Vec::new(),
        };
        VERBS.split_whitespace().for_each(|w| vocab.verbs.add(w));
        DESKTOP.split_whitespace().for_each(|w| vocab.names.add(w));
        NAMES.split_whitespace().for_each(|w| {
            vocab.names.add(w);
            vocab.spell(w);
        });
        for (source, limit, app) in [
            (apps.into_iter().collect::<Vec<_>>(), 400, true),
            (labels.into_iter().collect::<Vec<_>>(), 300, false),
        ] {
            for word in source.iter().take(limit).flat_map(|s| s.split(|c: char| !c.is_alphabetic())) {
                // Short fragments would match ordinary speech by accident.
                if (4..=20).contains(&word.chars().count()) {
                    vocab.screen.add(word);
                    if app {
                        vocab.spell(word);
                    }
                }
            }
        }
        vocab
    }

    fn spell(&mut self, word: &str) {
        // Ordinary words are never a repair target, only distinctive names.
        if word.chars().count() >= 5
            && frequencies().get(word.to_lowercase().as_str()).is_none_or(|z| *z < 5.0)
            && !self.spellings.iter().any(|(s, _)| s.eq_ignore_ascii_case(word))
        {
            self.spellings.push((word.to_owned(), phonetic(word)));
        }
    }

    pub(crate) fn can_start_command(previous: Option<&str>) -> bool {
        previous.is_none_or(|w| JOINERS.contains(&w))
    }

    /// Log-score adjustment for one lowercase word. Partial words earn only the
    /// name and verb bonus, which disappears if the word turns into something else.
    pub(crate) fn score(&self, word: &str, complete: bool, command: bool) -> f32 {
        let word = word.trim_matches(['.', ',', '?', '!']);
        if word.is_empty() {
            return 0.0;
        }
        let mut score = self
            .names
            .bonus(word, complete, NAME_BONUS)
            .max(self.screen.bonus(word, complete, SCREEN_BONUS));
        if command {
            score = score.max(self.verbs.bonus(word, complete, VERB_BONUS));
        }
        if complete {
            score += WORD + self.rarity(word);
        }
        score
    }

    fn rarity(&self, word: &str) -> f32 {
        let mut zipf = frequencies().get(word).copied();
        if [&self.names, &self.verbs, &self.screen].iter().any(|s| s.full.contains(word)) {
            zipf = Some(zipf.unwrap_or(0.0).max(5.5));
        }
        zipf.map_or(-UNKNOWN, |z| FREQUENCY * (z - 7.0))
    }

    fn known(&self, word: &str) -> bool {
        frequencies().contains_key(word)
            || [&self.names, &self.verbs, &self.screen].iter().any(|s| s.full.contains(word))
    }

    /// "Aba o navegador" is not a sentence. A soft R turns "abra" into "aba", so fix it
    /// when an article or a known name follows the very first word.
    pub fn repair_opening(&self, text: &str) -> String {
        let Some((first, rest)) = text.split_once(' ') else { return text.to_owned() };
        let next = rest.split(' ').next().unwrap_or("").trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
        let object = matches!(next.as_str(), "o" | "a" | "os" | "as")
            || (self.names.full.contains(&next));
        if object && matches!(first.to_lowercase().as_str(), "aba" | "abi" | "abe") {
            return format!("Abra {rest}");
        }
        text.to_owned()
    }

    /// "fobloxStudio" are two words. "YouTube" is one.
    fn unglue(&self, text: &str) -> String {
        text.split_whitespace().map(|token| {
            let letters: Vec<char> = token.chars().collect();
            let seam = (3..letters.len()).find(|i| letters[i - 1].is_lowercase() && letters[*i].is_uppercase());
            let word: String = letters.iter().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
            match seam.filter(|_| !self.known(&word) && !self.spellings.iter().any(|(s, _)| s.to_lowercase() == word)) {
                Some(i) => format!("{} {}", letters[..i].iter().collect::<String>(), letters[i..].iter().collect::<String>()),
                None => token.to_owned(),
            }
        }).collect::<Vec<_>>().join(" ")
    }

    /// Replaces words that do not exist ("minicraft", "gittub") with the one
    /// known name that sounds nearly the same. Real words are never touched.
    pub fn repair_names(&self, text: &str) -> String {
        let mut article = false;
        let text = &self.unglue(text);
        text.split_whitespace()
            .map(|token| {
                let word = token.trim_matches(|c: char| !c.is_alphanumeric());
                let low = word.to_lowercase();
                let noun = std::mem::replace(&mut article, ["o", "no", "do", "ao", "pelo"].contains(&low.as_str()));
                if let Some((_, name)) = AFTER_ARTICLE.iter().find(|(heard, _)| noun && *heard == low) {
                    return token.replacen(word, name, 1);
                }
                if word.chars().count() < 5 || !word.chars().all(char::is_alphabetic) || self.known(&low) {
                    return token.to_owned();
                }
                let sound = phonetic(word);
                let mut best: Option<(&str, f32)> = None;
                let mut tied = false;
                for (name, target) in &self.spellings {
                    let len = sound.chars().count().max(target.chars().count()) as f32;
                    let distance = crate::corrector::levenshtein(&sound, target) as f32 / len;
                    if distance > 0.34 {
                        continue;
                    }
                    match best {
                        Some((_, d)) if distance > d => {}
                        Some((_, d)) if distance == d => tied = true,
                        _ => (best, tied) = (Some((name.as_str(), distance)), false),
                    }
                }
                match best {
                    Some((name, _)) if !tied => token.replacen(word, name, 1),
                    _ => token.to_owned(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Rough Brazilian pronunciation key: accents, doubled letters and the usual
/// spellings of the same sound collapse into one form.
fn phonetic(word: &str) -> String {
    let mut s: String = word
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' => 'a',
            'é' | 'ê' => 'e',
            'í' | 'y' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' | 'ü' | 'w' => 'u',
            'ç' => 's',
            c => c,
        })
        .collect();
    for (from, to) in [("ph", "f"), ("sh", "x"), ("ch", "x"), ("qu", "k"), ("ck", "k"), ("th", "t"), ("c", "k")] {
        s = s.replace(from, to);
    }
    let mut out = String::with_capacity(s.len());
    for c in s.chars().filter(|c| *c != 'h') {
        if !out.ends_with(c) {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repairs_only_words_that_do_not_exist() {
        let v = Vocabulary::new(["ZapZap Desktop"], []);
        assert_eq!(v.repair_names("Abre o minicraft."), "Abre o Minecraft.");
        assert_eq!(v.repair_names("Entra no gittub e abra"), "Entra no GitHub e abra");
        assert_eq!(v.repair_names("Abra o discorde"), "Abra o Discord");
        assert_eq!(v.repair_names("Abre o fobloxStudio"), "Abre o Roblox Studio");
        assert_eq!(v.repair_names("Abre o YouTube e o PowerPoint"), "Abre o YouTube e o PowerPoint");
        // Real words stay, even when close to an app name.
        for text in ["Eu discordo dele", "Talvez ele discorde", "O padeiro e a pintora", "Manda para o Tiago", ""] {
            assert_eq!(v.repair_names(text), text);
        }
    }

    #[test]
    fn a_leading_aba_becomes_abra_only_before_something_to_open() {
        let v = Vocabulary::new([], []);
        assert_eq!(v.repair_opening("Aba o navegador."), "Abra o navegador.");
        assert_eq!(v.repair_opening("aba calculadora"), "Abra calculadora");
        for text in ["Aba anterior", "Aba", "Fecha a aba atual", "A aba do boné", ""] {
            assert_eq!(v.repair_opening(text), text);
        }
    }

    #[test]
    fn verbs_count_only_where_a_command_starts() {
        let v = Vocabulary::new([], ["Relatório Trimestral"]);
        assert!(v.score("abra", true, true) > v.score("aba", true, true));
        assert!(v.score("aba", true, false) > v.score("abra", true, false));
        assert!(v.score("trimestral", true, false) > v.score("bimestral", true, false));
        assert!(v.score("tausovídio", true, false) < -4.0);
        assert!(Vocabulary::can_start_command(None) && Vocabulary::can_start_command(Some("e")));
        assert!(!Vocabulary::can_start_command(Some("a")));
    }
}
