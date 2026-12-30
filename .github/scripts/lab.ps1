param([string]$run, [string]$what = "all")
if ($run -eq "here") { $exe = (Resolve-Path "target/debug/buadive.exe").Path } else {
  gh run download $run -R $env:GITHUB_REPOSITORY -n buadive-windows-x64 -D app
  $exe = (Get-ChildItem app -Recurse -Filter *.exe | Select-Object -First 1).FullName
}
New-Item -Force -ItemType Directory "$env:APPDATA/BUADive-Computer" | Out-Null
Copy-Item .github/scripts/lab-config.json "$env:APPDATA/BUADive-Computer/config.json"
$env:PYTHONIOENCODING = "utf-8"
Start-Process -NoNewWindow python -ArgumentList ".github/scripts/fake_model.py" -RedirectStandardOutput model.log -RedirectStandardError model.err
New-Item -Force HKLM:/SOFTWARE/Policies/Microsoft/Edge | Out-Null
Set-ItemProperty HKLM:/SOFTWARE/Policies/Microsoft/Edge HideFirstRunExperience 1 -Type DWord
Set-ItemProperty HKLM:/SOFTWARE/Policies/Microsoft/Edge PromotionalTabsEnabled 0 -Type DWord
Set-ItemProperty HKLM:/SOFTWARE/Policies/Microsoft/Edge TranslateEnabled 0 -Type DWord
$edge = "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe"
function Page($name) {
  Get-Process msedge -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2
  $file = (Resolve-Path "crates/buadive-agent/tests/pages/$name.html").Path.Replace("\", "/")
  Start-Process $edge -ArgumentList "--app=file:///$file", "--user-data-dir=$env:TEMP\lab-edge", "--no-first-run", "--no-default-browser-check", "--disable-sync", "--window-position=0,0", "--window-size=1000,720"
  Start-Sleep 9
}
function Ask($goal) {
  echo "=== $goal"
  $b = Get-Date
  & $exe run $goal 2>&1 | Out-String -Width 400
  echo "=== whole program: $([int]((Get-Date) - $b).TotalMilliseconds) ms"
}
function State($what) {
  echo "=== in front after ${what}:"
  (& $exe uia-dump --max-nodes 14 2>&1 | Out-String -Width 300).Split("`n") | Select-Object -First 12
}
if ($what -match "pages|all") {
  Page "menus"
  foreach ($g in "Cancele o run 31", "Cancele o run 25", "Cancele o run 22, por favor", "Quero ver o run 28") { Ask $g; Start-Sleep 1 }
  Page "late"; Ask "Clica em configurações"
  Page "note"; Ask "Escreva o texto combinado na nota"; Start-Sleep 1; Ask "Escreve bom dia pessoal"; State "Escreve bom dia"
  Page "video"; Ask "Quero guardar isto para depois"
}
if ($what -match "browser|all") {
  Get-Process msedge -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2
  Start-Process $edge -ArgumentList "https://example.com", "--no-first-run", "--window-position=0,0", "--window-size=1000,720"
  Start-Sleep 14
  State "start"
  foreach ($g in "Abre o site da Wikipédia", "Rola a página para baixo", "Abre uma nova aba", "Pesquisa por gatos no Google", "Volta para a página anterior", "Fecha a aba", "Abre o YouTube", "Pesquisa música relaxante no YouTube", "Fecha a aba do YouTube", "Abre a Wikipédia", "Vai para a aba anterior", "Atualiza a página", "Aumenta o zoom") {
    Ask $g; Start-Sleep 3; State $g
  }
}
if ($what -match "programs|all") {
  foreach ($g in "Abre o bloco de notas", "Escreve bom dia pessoal", "Fecha o bloco de notas sem salvar", "Abre a calculadora", "Fecha a calculadora", "Aumenta o volume", "Que horas são?", "Abre as configurações", "Fecha as configurações", "Abre o explorador de arquivos", "Abre a pasta de downloads", "Fecha a janela") {
    Ask $g; Start-Sleep 3; State $g
  }
}
if ($what -match "youtube|all") {
  Get-Process msedge -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2
  Start-Process $edge -ArgumentList "https://www.youtube.com/results?search_query=lofi+hip+hop", "--no-first-run", "--window-position=0,0", "--window-size=1000,720"
  foreach ($s in 4, 3, 6) { Start-Sleep $s; echo "=== youtube after $s more seconds"; & $exe uia-dump --max-nodes 160 2>&1 | Out-String -Width 400 }
}
if ($what -match "words|all") {
  Get-Process msedge -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2
  Start-Process $edge -ArgumentList "https://example.com", "--no-first-run", "--window-position=0,0", "--window-size=1000,720"
  Start-Sleep 14
  foreach ($g in "Toca lofi hip hop no YouTube", "Pausa o vídeo", "Que música é essa?", "Continua o vídeo", "Tira o som", "Tira o som", "Volta o som", "Abre a Wikipédia", "Procura a palavra livre na página", "Vai para o final da página", "Volta para o início da página",
    "Abre o YouTube", "Abre a Wikipédia", "Abre uma nova aba", "Pesquisa o preço do dólar", "Abre uma nova janela", "Fecha a aba", "Abre o histórico",
    "Abre o bloco de notas", "Escreve bom dia pessoal", "Copia tudo", "Minimiza o bloco de notas", "Maximiza o bloco de notas", "Fecha o bloco de notas sem salvar",
    "Abre a calculadora", "Fecha a calculadora", "Abre as configurações", "Fecha as configurações", "Abre a pasta de documentos", "Abre a pasta de downloads", "Fecha a janela", "Abre a lixeira", "Fecha a lixeira", "Abre o painel de controle", "Abre o menu iniciar", "Aperta esc", "Quanto é 15 vezes 8?") {
    Ask $g; Start-Sleep 3; State $g
  }
}
Get-Content model.log; Get-Content model.err
