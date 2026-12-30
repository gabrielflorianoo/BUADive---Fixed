"""Records test sentences in Brazilian Portuguese with a synthetic voice and fetches the speech
model that the app installs. "|" is where the speaker pauses in the middle of the sentence."""
import hashlib, io, pathlib, subprocess, sys, urllib.request, wave, zipfile

SENTENCES = [
    "Abra o bloco de notas.",
    "Clique em configurações.",
    "Pesquise no Google | qual é o melhor notebook para programar.",
    "Abra o YouTube | e coloque o último vídeo do canal.",
    "Escreva um e-mail para o João | dizendo que eu vou chegar atrasado amanhã.",
    "Feche essa aba | e volte para o Discord.",
    "Copie o texto que está na tela | e cole no bloco de notas | depois salve o arquivo.",
    "Eu queria que você abrisse o navegador | pesquisasse o preço do dólar | e me dissesse o resultado.",
    "Cancele a execução número trinta | e abra a vinte e nove.",
    "Aumente o volume | e pule para a próxima música.",
    "Mande uma mensagem no grupo da família | falando que o almoço vai ser ao meio dia.",
    "Compare os dois modelos | e me diga qual é melhor para objetos em três dimensões.",
    "Role a página para baixo | até aparecer a seção de comentários.",
    "Qual é a previsão do tempo para amanhã em São Paulo?",
]

# Names and abbreviations of a computer, and how people in Brazil say them.
TERMS = [
    ("Copia essa URL e abre o site.", "Copia essa u érri éli e abre o sáiti."),
    ("Copia a URL do site.", "Copia a u érri éli do sáiti."),
    ("Qual é o melhor modelo para 3D?", "Qual é o melhor modelo para três dê?"),
    ("Compare os dois para objetos 3D e jogos.", "Compare os dois para objetos três dê e jogos."),
    ("Abre o PDF que eu baixei.", "Abre o pê dê éfi que eu baixei."),
    ("Exporta isso em PDF.", "Exporta isso em pê dê éfi."),
    ("Abre o YouTube.", "Abre o iutúbi."),
    ("Pausa o vídeo do YouTube.", "Pausa o vídeo do iutúbi."),
    ("Abre o WhatsApp.", "Abre o uátizápi."),
    ("Manda no WhatsApp da minha mãe.", "Manda no uátizápi da minha mãe."),
    ("Vai pro Discord.", "Vai pro discórdi."),
    ("Fecha o Discord.", "Fecha o discórdi."),
    ("Abre o GitHub.", "Abre o guíti râbi."),
    ("Vai no GitHub e clica em Actions.", "Vai no guíti râbi e clica em équixons."),
    ("Clica em Run workflow.", "Clica em ran uôrquiflou."),
    ("Abre o Google Chrome.", "Abre o gúgou crômi."),
    ("Pesquisa no Google.", "Pesquisa no gúgou."),
    ("Abre o Brave.", "Abre o brêivi."),
    ("Fecha o Notepad.", "Fecha o noutipédi."),
    ("Abre o Spotify.", "Abre o espótifai."),
    ("Abre o Roblox Studio.", "Abre o róblocs istúdio."),
    ("Abre o Minecraft.", "Abre o máinicraft."),
    ("Abre o Blender.", "Abre o blênder."),
    ("Abre o VS Code.", "Abre o vê ésse côudi."),
    ("Abre o Paint.", "Abre o pêinti."),
    ("Abre o Gmail.", "Abre o gê mêiou."),
    ("Abre o ChatGPT.", "Abre o chéti gê pê tê."),
    ("Abre o Claude.", "Abre o clódi."),
    ("Pergunta para o DeepSeek.", "Pergunta para o dípi síqui."),
    ("Abre o Twitter.", "Abre o tuíter."),
    ("Abre o Instagram.", "Abre o instagrã."),
    ("Abre o TikTok.", "Abre o tíqui tóqui."),
    ("Abre a Netflix.", "Abre a nétiflics."),
    ("Abre a Steam.", "Abre a istím."),
    ("Faz o download do arquivo.", "Faz o daunlôudi do arquivo."),
    ("Clica no link.", "Clica no línqui."),
    ("Clica em login.", "Clica em loguím."),
    ("Tira um print da tela.", "Tira um príntchi da tela."),
    ("Liga o Wi-Fi.", "Liga o uái fái."),
    ("Abre o LinkedIn.", "Abre o línquedin."),
    ("Abre o Windows Explorer.", "Abre o uíndous explôrer."),
    ("Jarvis, fecha essa aba.", "Járvis, fecha essa aba."),
    ("Fecha o BUA Dive.", "Fecha o búa dáivi."),
    ("Aperta Ctrl C.", "Aperta contrôu cê."),
    ("Qual é a versão da API?", "Qual é a versão da a pê í?"),
    ("Abre o arquivo ZIP.", "Abre o arquivo zípi."),
    ("Qual IA é melhor?", "Qual í á é melhor?"),
    ("Abre o e-mail.", "Abre o iméiou."),
    ("Desinstala o mod.", "Desinstala o módi."),
    ("Atualiza o driver da GPU.", "Atualiza o dráiver da gê pê u."),
]

# Said once after a "não," with a pause and once as "não abre", in one breath.
ORDERS = [
    "abre o YouTube", "abre o Discord", "pesquisa receita de bolo", "fecha essa aba", "fecha o Discord", "clica em configurações", "copia esse texto", "toca a música", "desce a página",
    "escreve bom dia", "apaga esse arquivo", "manda a mensagem", "volta para a página anterior", "aumenta o volume", "cancela o último", "vai para a próxima aba",
]

out = pathlib.Path(sys.argv[1])
out.mkdir(parents=True, exist_ok=True)


def fetch(url, path, digest=None):
    data = urllib.request.urlopen(url, timeout=600).read()
    if digest and hashlib.sha256(data).hexdigest() != digest:
        raise SystemExit(f"{url} is not the file that was expected")
    if path:
        path.write_bytes(data)
    return data


# The same files and checks as in crates/buadive-app/src/install.rs.
fetch(
    "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-stt_pt_fastconformer_hybrid_large_pc-int8/resolve/main/model.int8.onnx",
    out / "pt-fastconformer.int8.onnx",
    "cc4135abd8cf485f2588fa584a9fd2e006e26ab5cae23703e3db37c9151f75b5",
)
wheel = fetch(
    "https://files.pythonhosted.org/packages/a9/3e/27039badc39a1b01628b6b40b1ff1bf4a886e6dfb2f311c483606b7c86f7/onnxruntime-1.32.0-cp312-cp312-win_amd64.whl",
    None,
    "efe7456952c243a05a53d5b8732953625144642c2f3989094277f6217f0c0c40",
)
with zipfile.ZipFile(io.BytesIO(wheel)) as z:
    name = next(n for n in z.namelist() if n.endswith("/onnxruntime.dll"))
    (out / "onnxruntime.dll").write_bytes(z.read(name))

subprocess.run([sys.executable, "-m", "piper.download_voices", "pt_BR-faber-medium", "--data-dir", str(out)], check=True)
from piper import PiperVoice, SynthesisConfig  # noqa: E402

voice = PiperVoice.load(str(out / "pt_BR-faber-medium.onnx"))
# The voice says everything a little differently each time. With less of that, two runs compare.
EVEN = SynthesisConfig(noise_scale=0.2, noise_w_scale=0.2)
rows = []
for i, sentence in enumerate(SENTENCES):
    files = []
    for j, piece in enumerate(sentence.split("|")):
        name = f"{i:02}-{j}.wav"
        with wave.open(str(out / name), "wb") as f:
            voice.synthesize_wav(piece.strip(), f, syn_config=EVEN)
        files.append(name)
    rows.append("\t".join([sentence.replace(" | ", " "), *files]))
(out / "list.tsv").write_text("\n".join(rows) + "\n", encoding="utf-8")
rows = []
for i, (sentence, spoken) in enumerate(TERMS):
    name = f"term-{i:02}.wav"
    with wave.open(str(out / name), "wb") as f:
        voice.synthesize_wav(spoken, f, syn_config=EVEN)
    rows.append(f"{sentence}\t{name}")
(out / "terms.tsv").write_text("\n".join(rows) + "\n", encoding="utf-8")
print(len(rows), "sentences")
rows = []
for i, order in enumerate(ORDERS):
    for kind, spoken in [("comma", f"Não, {order}."), ("breath", f"Não {order}."), ("order", f"{order.capitalize()}."), ("no", "Não.")]:
        name = f"no-{i:02}-{kind}.wav"
        with wave.open(str(out / name), "wb") as f:
            voice.synthesize_wav(spoken, f, syn_config=EVEN)
        rows.append(f"{kind}\t{order}\t{name}")
(out / "nos.tsv").write_text("\n".join(rows) + "\n", encoding="utf-8")
