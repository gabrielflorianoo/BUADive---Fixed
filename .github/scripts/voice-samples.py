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
from piper import PiperVoice  # noqa: E402

voice = PiperVoice.load(str(out / "pt_BR-faber-medium.onnx"))
rows = []
for i, sentence in enumerate(SENTENCES):
    files = []
    for j, piece in enumerate(sentence.split("|")):
        name = f"{i:02}-{j}.wav"
        with wave.open(str(out / name), "wb") as f:
            voice.synthesize_wav(piece.strip(), f)
        files.append(name)
    rows.append("\t".join([sentence.replace(" | ", " "), *files]))
(out / "list.tsv").write_text("\n".join(rows) + "\n", encoding="utf-8")
print(len(rows), "sentences")
