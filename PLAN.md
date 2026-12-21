# ZapFaster — plano de porte para Wear OS (Galaxy Watch 8)

Alvo: **SM-L320 (Galaxy Watch 8 40mm)** — Wear OS, Android 17 / API 37, usuário
**armeabi-v7a 32 bits** (sem arm64), tela redonda 438×438, 2 GB de RAM (~1,8 GB
visíveis), bateria ~325 mAh (capacidade modelada 288 mAh pelo Android).

Objetivo: um cliente WhatsApp enxuto em Rust (fork do ZapFast) empacotado em
**APK**, com mensagens, notas de voz, fotos e emojis funcionando em segundo
plano, e com consumo de bateria e RAM muito abaixo do app oficial.

---

## 1. Estado atual

- Fork: **`DuduSync/zapfaster`** (renomeado do fork já existente
  `DuduSync/zapfast`; continua como fork de `crmne/zapfast`), `main` sincronizada
  com o upstream.
- `zapfast` hoje: 167 arquivos `.rs`, ~243 mil linhas, 100% desktop
  (Linux/macOS/Windows): eframe/egui 0.38 + `fastframe-*` (tray, titlebar,
  Wayland/X11, rfd, arboard), chamadas/VoIP, vídeo, câmera, figurinhas/Lottie,
  transcrição, demo, atualizador automático, etc.
- `whatsapp-rust` (dependência fixada no rev `8d17998a…`): Tokio, SQLCipher +
  OpenSSL bundled, `ring`, rusqlite. Tem feature `voip` separada (calls), que
  não vamos usar.
- Rust no relógio: **validado**. Compilamos um hello-world
  `armv7-linux-androideabi` no Termux (rustc 1.100.1 + `rust-std-armv7-linux-androideabi`
  + `ndk-multilib`, clang 21 + lld, wrapper `--target=armv7a-linux-androideabi30`)
  e rodamos em `/data/local/tmp/hello` via adb: `rust ok no watch: 32 bits`.
- O NDK em `~/tmp/opencode/sdk` é host x86_64 e não executa no Termux; para
  builds locais usamos o clang do Termux; em CI usamos o NDK oficial x86_64.
- Medido no app oficial (mesma manhã, 3h31 de bateria): WhatsApp = **19,8 mAh
  (~5,7 mAh/h)**, 1h09 de wakelock, 173 execuções dos jobs
  `XmppLifecycleWorker`/`XmppLogoutWorker` (loop a cada ~30 s), 49m em
  background. Também estava isento de otimização (`deviceidle whitelist`,
  standby bucket 5, `RUN_ANY_IN_BACKGROUND: allow`).

---

## 2. Decisão de arquitetura

### 2.1 Recomendado — núcleo Rust + casca Android/Wear mínima (Kotlin)

- **Núcleo em Rust** (`zapfaster-core`, cdylib JNI, `armeabi-v7a`): protocolo
  `whatsapp-rust`, sessão/pareamento, SQLite/SQLCipher, envio/recebimento,
  download/upload de mídia (bytes), eventos para o Android.
- **Casca Android mínima em Kotlin/Compose for Wear OS**: UI redonda, teclado do
  sistema (IME/voz), notificações nativas com resposta inline, Foreground
  Service, `MediaRecorder`/`MediaPlayer` para áudio, `BitmapFactory` para
  imagens, permissões, modo ambiente. Carrega o `.so` Rust via JNI.
- Por quê:
  - Segundo plano "certinho" no Wear OS exige **Foreground Service** com tipo
    correto, `NotificationManager`, `RemoteInput`, `PendingIntent`, permissões em
    runtime, callbacks de rede e boot. Isso é código Android; fazer tudo via
    JNI dentro de winit/egui é mais complexo e frágil.
  - **Emojis a cores de graça** (fonte do sistema). egui exige pipeline próprio
    de emoji colorido (o ZapFast usa `fastframe-emoji` + rasterização), caro em
    RAM/tamanho.
  - **IME/teclado e ditado por voz** nativos no `TextField` do Compose.
  - **RAM/APK menores**: não embarcamos eframe/winit/wgpu/egui/fastframe,
    decodificadores de imagem/áudio, Lottie, codecs de chamada etc.
  - O que continua "do zapfast": `whatsapp-rust`, arquitetura de worker/fila e
    archive adaptada, SQLite, cripto `ring`, padrões de mídia/voz, licença MIT.

### 2.2 Alternativa 100% Rust/egui (plano B)

`egui` + `winit` + `android-activity` + `glow`/`wgpu` em `NativeActivity`
(`cargo-apk`/`cargo-ndk`), com JNI para Service/notificações/áudio e teclado
virtual próprio + fonte de emoji embutida. Mantém tudo em Rust, mas: IME do
relógio não é suportado de primeira pelo winit Android, emojis coloridos exigem
renderização extra, a UI desktop precisaria ser reescrita de qualquer forma e o
risco de RAM/estabilidade é maior. Só seguir por aqui se "tudo em Rust" for
requisito rígido.

---

## 3. Escopo

### 3.1 v0.1 (o que entra)

- Pareamento como dispositivo vinculado: **QR em tela cheia** e **código de 8
  caracteres** (fluxo "Link with phone number").
- Lista de conversas (avatar sob demanda, nome, última mensagem, horário,
  não lidas) + busca simples.
- Conversa: texto com emojis Unicode, recibos básicos (enviado/entregue/lido
  quando habilitado), separadores de data, **resposta com citação** (simples),
  indicador de digitando opcional.
- **Notas de voz**: gravar (MediaRecorder OGG/Opus, 16 kHz mono, ~24 kbps),
  enviar, baixar e tocar (MediaPlayer/AudioTrack) com foco de áudio.
- **Fotos**: receber, baixar só ao tocar, visualizar em tela cheia; enviar foto
  do seletor do relógio se disponível (senão fica para v0.2).
- **Emojis**: picker compacto (categorias + recentes, ~500–800 emojis comuns)
  usando a fonte de emoji do sistema; campo de texto com IME/voz do Wear OS.
- **Notificações** em segundo plano: uma por conversa (estilo mensagem),
  agrupadas, com **responder inline**, marcar como lida e toque para abrir a
  conversa; respeitando configurações de privacidade/som/vibração do relógio.
- Serviço em foreground persistente; sobrevive a tela apagada, troca de rede,
  reboot e atualização do app; sem jobs periódicos.
- Ajustes mínimos: desvincular aparelho, limpar cache, tamanho do banco,
  notificações on/off, recibos de leitura.
- Idioma: PT-BR (principal) + EN.

### 3.2 Cortado de propósito (com fallback visual)

| Recurso do ZapFast | ZapFaster |
| --- | --- |
| Chamadas/VoIP (áudio/vídeo), câmera, transcrição, `openh264`, `sonora`, `symphonia` | removido; chamadas perdidas viram mensagem de sistema no histórico se vierem do protocolo |
| Figurinhas (loja, importação, `.wastickers`), Lottie, GIF animado | removido; entra como placeholder `[Figurinha]` / `[GIF]` (v0.2 pode mostrar miniatura estática) |
| Enquetes, comunidades, canais/Updates, status, localização ao vivo, listas de transmissão | fora da v0.1; mensagens desses tipos caem em texto de fallback |
| Vídeo, pré-visualizações de link, wallpapers, temas custom, animações | removido; tema preto/branco AMOLED |
| Multi-conta, proxy, bloqueio por senha, tray, titlebar, auto-update, single-instance, autostart | removido |
| Demo/tour/assets de marketing, i18n completo, fontes embutidas | removido; só PT-BR/EN |
| Prefetch de mídia/histórico completo, cache ilimitado | só sob demanda; banco e cache com teto rígido |

---

## 4. Estrutura do repositório (branch `wear-os`)

```
Cargo.toml                  # workspace novo (members: crates/zapfaster-core, crates/zapfaster-cli)
crates/
  zapfaster-core/           # Rust: whatsapp-rust + sessão + store + mídia + JNI
  zapfaster-cli/            # binário headless p/ testar no relógio via adb shell
android/                    # projeto Gradle (Kotlin + Compose for Wear OS)
  app/src/main/...
  app/src/main/jniLibs/armeabi-v7a/libzapfaster_core.so  (gerado)
docs/
PLAN.md
```

- O código desktop do ZapFast continua no histórico/upstream; na branch
  `wear-os` não é compilado (o objetivo é um APK enxuto). `main` fica para
  acompanhar o upstream e a branch carrega o porte.

### 4.1 `zapfaster-core` (Rust)

- Dependências: `whatsapp-rust` (rev fixado; features `sqlite-storage`,
  `tokio-transport`, `tokio-runtime`, `ureq-client`, `tokio-native`, `ring`;
  **sem** `voip`), `tokio` (`rt`, `sync`, `time`, `fs`, `net`, `io-util`),
  `rusqlite` + SQLCipher/OpenSSL, `serde`/`serde_json`, `jni`, `anyhow`,
  `qrcode`, `zeroize`, `log`.
- **Sem**: egui/eframe/fastframe, rodio, image/webp, resvg, lottie, openh264,
  sonora, symphonia, opus (áudio via Android), directories, keyring, rfd, etc.
- Runtime Tokio **current-thread**, blocking pool no máximo 1–2 threads.
- Responsabilidades:
  - pareamento (QR + código), reconexão com backoff exponencial, logout;
  - store SQLite (SQLCipher) com modo WAL, `cache_size` ~2 MB, `mmap_size=0`;
  - histórico limitado (ex.: últimas 100 mensagens por conversa e/ou 30 dias,
    banco com teto ~50 MB, poda automática);
  - texto (com emoji), imagem (download/upload de bytes), voz (recebe arquivo
    OGG/Opus + duração e envia), recibos, marcar lido, reações quando barato;
  - sem prefetch de mídia, sem histórico antigo, sem presence online;
  - eventos para o Kotlin: estado de conexão, nova mensagem, conversa
    atualizada, mídia pronta, erro.
- API JNI (esboço): `nativeStart(filesDir, cacheDir)`, `nativeLinkStatus()`,
  `nativePairCode()`, `nativeLogout()`, `nativeListChats(offset, limit)`,
  `nativeMessages(chatId, before, limit)`, `nativeSendText(chatId, text)`,
  `nativeSendVoice(chatId, path, durationMs)`, `nativeSendImage(...)`,
  `nativeDownloadMedia(msgId)`, `nativeMarkRead(chatId)`, callbacks
  `onConnectionState`, `onIncomingMessage`, `onChatChanged`, `onMediaReady`.
- `zapfaster-cli`: pareia por código no terminal, lista conversas, envia/recebe
  texto/voz, imprime status — serve para validar o protocolo no relógio antes
  de qualquer UI.

### 4.2 `android/` (Kotlin, Wear OS)

- Pacote `com.dudusync.zapfaster`; `minSdk 30`, `compileSdk/targetSdk 36`;
  `abiFilters = ["armeabi-v7a"]`; R8 + `shrinkResources`.
- UI: **Compose for Wear OS (Material3)**; se o PSS estourar a meta, trocar
  telas críticas para Views. Telas: pareamento, conversas, conversa, composer,
  picker de emoji, gravação/player de voz, visualizador de imagem, ajustes.
- Layout redondo 438×438: conteúdo dentro do inset circular (~360 px na
  largura útil), fundo preto AMOLED, texto claro, alvos ≥ 48 dp, sem sombras/blur
  e sem animações pesadas; renderização pausada quando a tela apaga.
- **Serviço em foreground**: tipo `remoteMessaging` (Android 14+; se o Wear OS
  não honrar, cair para `specialUse` com justificativa); canal de notificação
  silencioso `IMPORTANCE_MIN`, `START_STICKY`, `stopWithTask=false`; reinicia em
  `BOOT_COMPLETED`/`MY_PACKAGE_REPLACED`; `ConnectivityManager` para reconectar
  na hora que a rede volta. **Sem JobScheduler/AlarmManager periódicos.**
  Não pedir isenção de otimização de bateria por padrão; medir e só então
  avaliar.
- **Notificações**: canal `messages`, `MessagingStyle` (título = conversa,
  texto = remetente + mensagem), agrupadas por conversa, `RemoteInput`
  ("Responder") → JNI `nativeSendText`, ação "Marcar como lida", toque abre a
  conversa via deep link; respeitar bloqueio de tela/privacidade do sistema.
- **Áudio**: `MediaRecorder` (`OutputFormat.OGG` + `AudioEncoder.OPUS`, 16 kHz,
  mono, ~24 kbps) → arquivo + duração; `MediaPlayer` para tocar OGG/Opus com
  foco de áudio e rota do relógio/Bluetooth. Permissão `RECORD_AUDIO` pedida só
  ao gravar pela primeira vez. Se o MediaRecorder OGG/Opus não funcionar bem no
  aparelho, fallback para `opus`/`ogg` no Rust.
- **Imagens**: `BitmapFactory` com `inSampleSize` para ≤ 438 px, `RGB_565`
  quando possível; cache de memória 8–12 MB (LRU) + disco 50 MB; decodificação
  fora da thread principal.
- **Emojis**: fonte do sistema; picker com lista estática compacta (~500–800
  emojis comuns + recentes salvos em SharedPreferences/DataStore). Nada de
  rasterizar fonte.
- Permissões: `INTERNET`, `POST_NOTIFICATIONS` (runtime), `RECORD_AUDIO`
  (runtime), `VIBRATE`, `WAKE_LOCK`, `FOREGROUND_SERVICE`,
  `FOREGROUND_SERVICE_REMOTE_MESSAGING`, `RECEIVE_BOOT_COMPLETED`.

---

## 5. Bateria e RAM — metas e técnicas

Metas (medidas com `dumpsys batterystats`, `dumpsys meminfo`, `dumpsys power`):

| Métrica | Meta | Referência (app oficial medido) |
| --- | --- | --- |
| APK (armeabi-v7a) | ≤ 20 MB (alvo 12–18) | — |
| PSS em background | ≤ 60 MB (alvo 35–50) | — |
| PSS com conversa aberta | ≤ 120 MB (alvo 70–100) | — |
| Dreno em idle (tela off, 8 h) | ≤ 1%/h do app (~≤ 3 mAh/h); alvo ≤ 0,5%/h | WhatsApp oficial ~5,7 mAh/h (19,8 mAh/3h31) |
| Wakelock parcial do app em idle | < 60 s/h | 1h09 em 3h31 (~19 min/h) |
| Jobs periódicos | 0 | 173 jobs XMPP em 3h31 |
| CPU média em idle | < 1% | — |
| Banco / cache em disco | ≤ 50 MB / ≤ 50 MB | — |

Técnicas:

- **Rust**: `opt-level = "z"` (ou `"s"`), `lto = "thin"`, `codegen-units = 1`,
  `panic = "abort"`, `strip = true`; `armv7-linux-androideabi` com
  `-C target-feature=+neon` (Cortex-A78 suporta; validar).
- **Rede**: uma única WebSocket persistente via `whatsapp-rust`; backoff
  exponencial (1 s → … → 5 min) com reset imediato no callback de rede; sem
  polling; sem presence/online; sem prefetch; sync inicial só do recente.
- **CPU/wakeups**: runtime Tokio current-thread; trabalho de rede/cripto na
  mesma thread; mídia só ao tocar; zero timers periódicos; UI não roda com tela
  apagada; usar `onTrimMemory` para soltar bitmaps/caches.
- **SQLite**: WAL, cache 2 MB, sem mmap; índice mínimo; poda por conversa/tempo.
- **Imagens**: nunca decodificar o original inteiro; `inSampleSize` para 438 px;
  reciclar bitmaps; cache LRU pequeno; disco com limpeza LRU.
- **Notificações**: agrupar por conversa; nada de som/vibração no canal do
  serviço; só canal de mensagens alerta.
- **Medição obrigatória em cada fase**: sessão de 3–8 h com tela apagada e
  depois com tráfego controlado; comparar UID do ZapFaster com o WhatsApp
  oficial no mesmo relógio.

---

## 6. Build e empacotamento

- **Core local (Termux)**: rustc 1.100.1 + `rust-std-armv7-linux-androideabi` +
  `ndk-multilib`; linker wrapper:
  `clang --target=armv7a-linux-androideabi30 -fuse-ld=lld -L$PREFIX/opt/ndk-multilib/arm-linux-androideabi/lib -L$PREFIX/arm-linux-androideabi/lib`;
  `CC_armv7_linux_androideabi` apontando para o mesmo wrapper (OpenSSL/SQLCipher
  via `cc`).
- **CI (recomendado para o APK)**: GitHub Actions `ubuntu-latest` com NDK r27 +
  `cargo-ndk`/cargo configurado + JDK 21 + Gradle + Android SDK 36 → gera
  `zapfaster-armeabi-v7a.apk` como artefato/release. O Termux local tem Java 21,
  Gradle e SDK 36, mas o celular tem só ~5,9 GB livres (cargo target grande);
  CI evita esse aperto.
- Assinatura: keystore de debug para desenvolvimento; keystore de release
  gerado à parte e guardado fora do git (Drive/cofre). `versionCode` simples.
- Instalação: `adb install -r zapfaster.apk`.

---

## 7. Fases e entregáveis

- **F0 — Fundação (feito em parte)**
  - [x] Fork `DuduSync/zapfaster` (renomeado, ainda fork de `crmne/zapfast`) e
    `main` sincronizada com upstream.
  - [ ] branch `wear-os`, `PLAN.md`, esqueleto do workspace + CI.
- **F1 — Núcleo headless rodando no relógio**
  - `zapfaster-core` + `zapfaster-cli` compilando para `armv7-linux-androideabi`
    (inclui OpenSSL/SQLCipher armv7 e `whatsapp-rust` sem `voip`).
  - Parear por código, receber/enviar texto, baixar imagem, gravar/enviar/tocar
    voz via arquivo, persistir em SQLite; rodar via adb shell; medir RSS/CPU em
    idle. Entregável: binário + log de medição.
- **F2 — Casca APK + segundo plano**
  - Projeto Gradle, `.so` JNI, Foreground Service `remoteMessaging`,
    notificações com resposta inline, permissões, boot/rede; tela mínima de
    status/pareamento. Entregável: APK que fica vivo e notifica com tela off.
- **F3 — UI Wear completa**
  - Pareamento (QR/código), conversas, conversa, composer com IME/emoji picker,
    voz (gravar/tocar), imagem, ajustes; layout redondo e tema preto.
    Entregável: APK usável no dia a dia.
- **F4 — Dieta e tuning**
  - Remover do binário tudo que ficou de fora; apertar caches/fila/histórico;
    medir `batterystats`/`meminfo` em 3–8 h vs WhatsApp oficial; corrigir
    vazamentos/loops. Entregável: relatório de métricas dentro das metas.
- **F5 — Release**
  - APK assinado, README PT-BR, instruções de pareamento/instalação, release no
    GitHub; opcional depois: tile/complicação, reações, figurinha estática.

---

## 8. Riscos e mitigação

| Risco | Mitigação |
| --- | --- |
| Build armv7 de SQLCipher/OpenSSL/`ring` | validar cedo na F1; CI com NDK oficial; fallback: SQLite sem SQLCipher na v0.1 + dados sensíveis via Keystore |
| `whatsapp-rust` não qualificado p/ Android armv7 | tratar como "unqualified": testes reais no relógio, pin do rev do ZapFast, patches mínimos |
| Cliente não oficial (ToS/ban) | testar com número secundário; manter pareamento como dispositivo vinculado normal; sem automação/spam |
| Wear OS matar o serviço / Doze | FGS `remoteMessaging`, canal silencioso, boot receiver, reconexão por callback de rede; medir sem isenção de bateria primeiro; se necessário, pedir isenção ao usuário |
| Limite de 6 h de FGS `dataSync` (Android 15+) | usar `remoteMessaging`; fallback `specialUse`; nunca `dataSync` |
| RAM do relógio (~70 MB livres + swap) | metas de PSS, cache curto, sem egui/eframe, imagens reduzidas, Tokio single-thread |
| IME/teclado do relógio | usar teclado/voz nativo via Compose (`TextField`); não custom IME |
| MediaRecorder OGG/Opus indisponível/estranho | testar API 37; fallback codificador Opus no Rust (`opus`+`ogg`, já no ecossistema ZapFast) |
| Rede quando Wi-Fi está off (só BT com o celular) | validar que `whatsapp-rust` usa a rede padrão via tethering Bluetooth; reconectar por callback |
| Armazenamento do celular para build local | CI para o build completo; local só core/checks |
| Divergência do upstream | `main` sincronizada; porte isolado em `crates/` + `android/` na branch `wear-os` |

---

## 9. Decisões pendentes (confirmar antes da F1)

1. **UI**: Kotlin/Compose + núcleo Rust (recomendado) ou 100% Rust/egui (plano B)?
2. Package `com.dudusync.zapfaster` ok?
3. Voz + texto + imagem + emojis entram na v0.1; reações/citações/respostas
   ficam para v0.1.1 ou entram já?
4. Testar com número secundário (risco de ban do número principal)?
5. Onde guardar o keystore de release (gero um e salvo no Drive/cofre)?

---

## 10. Ajustes confirmados pelo dono (21/12)

- Fluxo obrigatório do MVP: **abrir app → QR → escanear → logado → mostra mensagens → notificações**.
- O **teclado nativo do relógio já tem emoji**: não fazer picker de emoji nem teclado próprio;
  o composer usa `EditText` com o IME do Wear OS.
- **Sem figurinhas** (e sem Lottie/GIF): figurinha recebida vira placeholder `[Figurinha]`.
- Tem que rodar em **qualquer batata**, inclusive versões antigas: `minSdk 23`
  (Android 6 / Wear OS 2+), **Views nativas em Java** (sem Compose, sem AndroidX,
  sem Kotlin stdlib), APIs novas protegidas por `Build.VERSION.SDK_INT`
  (canal de notificação só 26+, `remoteMessaging` só 34+). ABIs **arm64-v8a +
  armeabi-v7a**.
- **Não pode travar e tem que ser bonito/aconchegante**: tema AMOLED escuro com
  verde WhatsApp, tipografia Roboto do sistema, alvos de toque grandes, estados
  vazios, ripple nos botões, fundo preto puro, lista com ViewHolder, cache JSON
  limitado (50 conversas / 120 mensagens por conversa), Tokio single-thread.

### Escopo do MVP (implementado na branch `wear-os`)

- `crates/zapfaster-core`: Rust/cdylib, `whatsapp-rust` sem `voip`, SQLCipher não
  necessário (store SQLite bundled), archivo em `archive.json`, JNI para Java.
- Pareamento por QR gerado no Rust (`qrcode`, matriz passada ao `QrView` Java),
  sessão persistida no SQLite do `whatsapp-rust`, reconexão automática.
- Histórico via `HistorySync` (streaming, uma conversa por vez) com nomes de
  `pushnames`; mensagens ao vivo via `on_message`.
- Envio de texto, marcação de read local, notificações com resposta inline
  (`RemoteInput`), serviço em foreground para sobreviver com a tela apagada.
- Build **sem Gradle**: `aapt2` + `javac` + `d8` + `apksigner`, via
  `scripts/build-apk.sh`; CI em `.github/workflows/wear.yml` gera o APK assinado.
- Mídia/áudio (download, player, gravador) ficam para v0.2: no MVP aparecem
  placeholders (`📷 Foto`, `🎤 Áudio`, `🏷️ Figurinha`).

### Fluxo de teste sem emulador e sem mexer na resolução do celular

- No celular rooteado (SM-S938B, Snapdragon 8 Elite): adb TCP em `127.0.0.1:5555`
  + `scrcpy --new-display=438x438/300` headless cria um **display virtual** do
  tamanho do relógio; `am start --display <id>` + `screencap -d <id>` geram PNGs.
- No relógio: `adb -s 192.168.100.139:<porta> install -r` e `screencap` direto.

