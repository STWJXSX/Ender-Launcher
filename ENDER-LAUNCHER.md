# Ender Launcher: especificación completa

Launcher de Minecraft Java para Linux y Windows. Nativo, ligero, con estética de Minecraft propia y muy personalizable.

Este documento es autosuficiente: está escrito para que una conversación nueva construya el launcher entero sin más contexto.
Los datos marcados con ✔ se comprobaron contra el servicio o el programa real el 2026-12-25. Los marcados con ◇ vienen de conocimiento general: compruébalos antes de apoyarte en ellos.

---

## 0. Instrucciones para quien lo construya

**Objetivo:** dejar un launcher que compile, funcione y se vea como `referencia/inicio.png`, no un esqueleto.

1. Lee este documento entero y mira `referencia/inicio.png` antes de escribir código.
2. Trabaja por fases (sección 14), en orden. No pases de fase sin cumplir su criterio de aceptación.
3. No pares a preguntar lo que ya está decidido aquí. Si algo no está decidido, elige lo más simple que encaje y anótalo en `DECISIONES.md`.
4. Prohibido dejar `todo!()`, botones que no hacen nada, datos falsos en la interfaz o pantallas "próximamente". Si algo no llega a entrar, no aparece en la interfaz y se dice en el resumen final.
5. Comprueba lo visual con capturas reales (sección 13), no de memoria.
6. Antes de escribir `.slint`, lee la guía que trae el propio crate: `~/.cargo/registry/src/*/slint-1.19.1/skills/slint/SKILL.md` y sus ficheros `guidance/` ✔.
7. Al terminar, di con claridad qué funciona probado, qué está hecho pero sin probar (y por qué) y qué falta.

**Lo que solo puede aportar el usuario** (nada de esto bloquea el desarrollo):

| Qué | Para qué | Mientras no exista |
|---|---|---|
| Clave de la API de CurseForge | Buscar en CurseForge | La fuente CurseForge no aparece; Modrinth cubre todo |
| URL del repositorio | User-Agent y actualizaciones | User-Agent `ender-launcher/<versión>` y actualizador desactivado |
| Licencia del proyecto | Publicar | No crear `LICENSE`; recordárselo en el resumen |

Nunca pongas el correo ni el nombre del usuario en el código, en el User-Agent ni en ninguna petición.

---

## 1. Decisiones cerradas

| Tema | Decisión | Motivo |
|---|---|---|
| Lenguaje | Rust, edición 2024 | Un binario nativo, sin runtime |
| Interfaz | Slint 1.19.1 ✔ | Nativa, sin motor web |
| Renderer | **`renderer-software`** por defecto | Misma ventana con lista de 500 filas: **48 MB de RSS frente a 199 MB con FemtoVG** ✔ (compilación de desarrollo, Linux) |
| Mientras se juega | La interfaz se cierra del todo y queda un proceso vigilante mínimo | Consumo casi nulo durante la partida |
| Mods | Modrinth como fuente principal, CurseForge opcional + soporte para mods propios del launcher | Libertad total para mods externos y funciones propias tipo cliente |
| Loaders | Vanilla, Fabric, Quilt, NeoForge, Forge | Cubren casi todo |
| Cuentas | Locales (sin conexión, solo nombre de jugador) | Sin login de Microsoft ni dependencias externas |
| Idiomas | Español e inglés, desde el primer día | |
| Plataformas | Linux x86_64 y Windows x86_64 | Mojang no publica Java para Linux ARM ✔ |

**Fuera de alcance:** Bedrock, macOS, telemetría y publicidad.

---

## 2. Arquitectura

```
Ender-Launcher/
├── Cargo.toml                 workspace
├── crates/
│   ├── ender-core/            toda la lógica, sin Slint
│   │   └── src/
│   │       ├── paths.rs       rutas por sistema
│   │       ├── config.rs      ajustes globales, versionados
│   │       ├── net/           cliente HTTP, descargas, caché
│   │       ├── meta/          manifiesto, versiones, reglas, herencia
│   │       ├── java/          detección y descarga
│   │       ├── loaders/       fabric, quilt, neoforge, forge
│   │       ├── instance/      modelo, crear, clonar, copias
│   │       ├── launch/        argumentos, classpath, nativos
│   │       ├── auth/          perfiles locales (nombre y UUID offline)
│   │       ├── content/       modrinth, curseforge, instalar, actualizar
│   │       ├── compat/        lectura de jars, rangos, diagnóstico
│   │       ├── packs/         mrpack, curseforge, prism
│   │       ├── crash/         análisis de fallos
│   │       └── theme.rs       temas
│   └── ender-launcher/        binario
│       ├── src/{main,watch,bridge}.rs
│       └── ui/                .slint, fuentes, arte, traducciones
├── xtask/                     generar arte, empaquetar
├── referencia/                maqueta aprobada
└── .github/workflows/
```

**Reglas**
- `ender-core` no depende de Slint y se puede probar entero sin ventana.
- El hilo de la interfaz nunca hace red, disco ni hashing. Un runtime de Tokio con 2 hilos hace la E/S; el hashing y los ZIP van a `spawn_blocking`.
- Comunicación: la interfaz envía `Command` por un canal; el núcleo responde con `Event`, aplicado con `slint::invoke_from_event_loop`. Agrupa el progreso a un máximo de 10 eventos por segundo.
- Toda tarea larga es cancelable (`CancellationToken`) y aparece en el panel de tareas.
- Errores: `thiserror` en el núcleo. Cada error que llega al usuario dice qué ha pasado, por qué y qué hacer, con un botón para la solución si existe.
- Una sola instancia del launcher. Abrirlo otra vez enfoca la ventana existente.

### Proceso vigilante
Al pulsar Jugar:
1. La interfaz prepara todo y lanza `ender-launcher --watch`.
2. Le pasa el trabajo **por stdin** (en lugar de saturar los argumentos de línea de órdenes).
3. Cuando el juego está vivo, la interfaz termina de verdad.
4. El vigilante no inicializa Slint ni Tokio: hace de padre del juego, escribe el registro, cuenta el tiempo jugado y espera.
5. Al salir, si el código es distinto de 0 o hay informe de fallo nuevo, reabre la interfaz en el diagnóstico. Si salió bien, hace lo que diga el ajuste.

Ajuste "Al empezar a jugar": **Cerrar la ventana (por defecto)** · Minimizar · Dejar abierta. "Al terminar": Volver a abrir (por defecto) · No hacer nada.

### Dependencias
Versiones existentes a 2026-12-25 ✔. Las APIs mayores cambian: consulta docs.rs antes de usarlas, no escribas de memoria.

`slint 1.19.1` (`default-features = false`, `["std","compat-1-2","backend-winit","renderer-software"]`) · `slint-build 1.19.1` · `tokio 1.55` · `reqwest 0.13` (rustls, json, stream, gzip) · `serde 1` · `serde_json 1` · `toml 1.2` · `zip 9` · `sha1 0.11` · `sha2 0.11` · `directories 6` · `tracing 0.1` + `tracing-subscriber 0.3` · `thiserror 2` · `image 0.25` (solo png, jpeg, **webp**: los iconos de Modrinth son webp ✔) · `sysinfo 0.40` · `rfd 0.18` · `open 5` · `trash 5` · `fastnbt 2` · `pulldown-cmark 0.13` · `interprocess 2` · `notify 9` · `discord-rich-presence 1` (opcional) · dev: `wiremock 0.6`, `insta 1`.

No uses el crate `semver` para versiones de mods: no sigue sus reglas (sección 7.3).

Perfil release: `opt-level = 3`, `lto = "fat"`, `codegen-units = 1`, `strip = true`, `panic = "abort"`.

---

## 3. Datos en disco

| | Linux | Windows |
|---|---|---|
| Datos | `$XDG_DATA_HOME/ender-launcher` | `%APPDATA%\EnderLauncher` |
| Ajustes | `$XDG_CONFIG_HOME/ender-launcher` | `%APPDATA%\EnderLauncher\config` |
| Caché | `$XDG_CACHE_HOME/ender-launcher` | `%LOCALAPPDATA%\EnderLauncher\cache` |

Modo portátil: si existe `portable.txt` junto al ejecutable, todo va a `./data`. La carpeta de datos se puede mover desde Ajustes.

```
datos/
├── meta/            manifiestos y JSON de versión
├── libraries/       formato maven, compartido
├── assets/          indexes/ y objects/, compartido
├── java/            runtimes descargados
├── store/           mods por sha512, compartidos entre instancias
├── themes/          temas del usuario
├── accounts.json    perfiles de jugador locales
└── instances/<id>/
    ├── instance.toml
    ├── content.json     qué hay instalado y de dónde
    ├── icon.png
    ├── backups/
    └── minecraft/       gameDir
```

- `store/` ahorra disco: se enlaza a la instancia con enlace duro y, si no se puede (otro disco), se copia. Nunca modifiques un fichero enlazado: escribe uno nuevo y reemplaza.
- Escrituras atómicas siempre: temporal en la misma carpeta, `fsync` y renombrar.
- Todos los ficheros llevan `schema = N` y migraciones. Antes de migrar, copia el anterior.
- Lo que se borra va a la papelera, con confirmación que nombra lo que se pierde ("Se borrarán 3 mundos").

`instance.toml`:
```toml
schema = 1
id = "supervivencia"
name = "Supervivencia 26.4"
minecraft = "26.4.1"
group = "Principal"
slot = 1                 # ranura 1-9 de acceso rápido, opcional
created = "…"
last_played = "…"
playtime_seconds = 0

[loader]
kind = "fabric"          # vanilla | fabric | quilt | neoforge | forge
version = "0.20.1"

[overrides]              # solo lo que difiere del ajuste global
memory_mb = 6144
java_path = ""
jvm_args = []
window = { width = 1280, height = 720, fullscreen = false }
env = {}
wrapper = ""
pre_launch = ""
post_exit = ""

[look]
scene = "end"
accent = ""

[pack]                   # si viene de un modpack
source = "modrinth"
project = "…"
version = "…"
```

---

## 4. Descargar y arrancar el juego

### 4.1 Endpoints ✔
| Uso | URL |
|---|---|
| Versiones | `https://piston-meta.mojang.com/mc/game/version_manifest_v2.json` |
| Java | `https://launchermeta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json` |
| Assets ◇ | `https://resources.download.minecraft.net/<2 primeros>/<hash>` |
| Noticias | `https://launchercontent.mojang.com/v2/news.json` |
| Notas de versión | `https://launchercontent.mojang.com/v2/javaPatchNotes.json` |
| Java alternativo | `https://api.adoptium.net/v3/assets/latest/<n>/hotspot?architecture=x64&image_type=jre&os=<linux\|windows>` |

La versión actual es la 26.4.1. Mojang cambió de numeración: 1.21.11 → 26.1 → … → 26.4.1 ✔. **No des por hecho que las versiones empiezan por "1."**. Ordena por `releaseTime`, no comparando números. Hay 936: 105 releases, 770 snapshots y 61 antiguas ✔.

### 4.2 Descargas
- Hasta 16 a la vez (configurable), reintentos con espera exponencial y 3 intentos.
- Verifica tamaño y hash siempre. Descarga a `.part`, verifica y renombra.
- Si el fichero existe y el tamaño coincide, no lo rehashees en cada arranque; "Reparar" lo verifica todo.
- Los JSON se cachean con ETag. **Sin conexión, lo ya instalado tiene que arrancar.**
- Comprueba el espacio libre antes de empezar.
- Muestra progreso real en bytes, velocidad y tiempo restante.

### 4.3 El JSON de versión: diferencias reales ✔
| Detalle | Qué hacer |
|---|---|
| Hasta 1.12.2: `minecraftArguments` (texto) y sin `arguments.jvm` | Separar por espacios y añadir los JVM clásicos: `-Djava.library.path`, `-cp` |
| Modernas: `arguments.game` y `arguments.jvm` con reglas | Evaluar `rules` |
| `value` puede ser texto **o** lista | Aceptar ambos |
| Reglas por `os.name`, `os.arch` y, en 26.x, **`os.versionRange {min,max}`** | Implementar las tres |
| 26.x añade **`arguments["default-user-jvm"]`** (ZGC, memoria…) | Son los argumentos por defecto del usuario: usarlos si no ha puesto los suyos, y sin duplicar `-Xmx` ni el recolector |
| 26.x usa **subcarpetas**: `${natives_directory}/java`, `/jna`, `/lwjgl`, `/netty` | Crear esas cuatro carpetas antes de arrancar |
| 1.8.9 y 1.12.2: nativos en `natives` + `downloads.classifiers` | Extraer respetando `extract.exclude` |
| Modernas: nativos como librerías normales `:natives-linux` | Van al classpath, no se extraen |
| `logging.client` | Descargar el XML de log4j y pasar su argumento. Es también la mitigación de Log4Shell en versiones antiguas |
| Assets muy antiguos (`virtual`, `map_to_resources`) ◇ | Reconstruir el árbol de ficheros |

Sin reglas se permite; con reglas se parte de "no" y gana la última que coincida. Las funciones (`features`) son: `is_demo_user`, `has_custom_resolution`, `has_quick_plays_support`, `is_quick_play_singleplayer`, `is_quick_play_multiplayer`, `is_quick_play_realms` ✔.

**Variables:** `auth_player_name, version_name, game_directory, assets_root, assets_index_name, auth_uuid, auth_access_token, clientid, auth_xuid, user_type (legacy), version_type, user_properties ({}), natives_directory, launcher_name, launcher_version, classpath, classpath_separator, library_directory, resolution_width, resolution_height, quickPlayPath, quickPlaySingleplayer, quickPlayMultiplayer, quickPlayRealms, game_assets, auth_session`. Una variable sin resolver es un error con nombre, nunca un `${…}` que llega a Java.

**Herencia (`inheritsFrom`)**: el hijo sustituye `mainClass`, `id` y `minecraftArguments`; los `arguments` se concatenan (padre y luego hijo); las librerías del hijo van primero y, ante el mismo `grupo:artefacto[:clasificador]`, gana el hijo. Compara con clasificador, o te cargarás los nativos.

### 4.4 Java
`javaVersion.component` indica cuál usar ✔: `jre-legacy` (8), `java-runtime-alpha` (16), `-beta` y `-gamma` (17), `-delta` (21), `-epsilon` (25, la de 26.x). Si falta el campo, Java 8.

- Se descarga solo, según el manifiesto. Las entradas son `directory`, `file` (con `executable`) y **`link`** (enlaces simbólicos) ✔.
- Alternativa si Mojang no tiene esa versión: Adoptium, verificando `checksum` (sha256) ✔.
- El usuario puede elegir otro Java. Se detecta con `java -XshowSettings:properties -version` y se avisa si la versión mayor no sirve.
- En Windows, `javaw.exe`. En Linux busca también en `/usr/lib/jvm`.

### 4.5 Construir la orden
1. Memoria: `-Xmx` del ajuste. Por defecto, ¼ de la RAM, entre 2 y 8 GB; aviso si se pasa del 70 %.
2. JVM de la versión, luego los del usuario, `mainClass` y argumentos del juego.
3. `current_dir` = `minecraft/` de la instancia.
4. **Windows limita la línea de órdenes a 32 767 caracteres.** Si se supera: con Java 9 o superior, fichero `@argfile` con los argumentos JVM; con Java 8, variable de entorno `CLASSPATH`.
5. Linux, opciones por instancia: GameMode, MangoHud, GPU dedicada (`DRI_PRIME=1` o las variables PRIME de NVIDIA). Solo se muestran si están instaladas.
6. Usa `Command` con argumentos separados, nunca una shell. Las órdenes previas y posteriores del usuario son la única excepción y se avisan al importar un perfil.

### 4.6 Jugar sin cuenta (perfil local)
**No hay login de Microsoft.** Basta con descargar la versión de Minecraft y el loader que quieras (Vanilla, Fabric, Quilt, NeoForge o Forge), elegir un nombre de jugador y pulsar Jugar.

- **Perfil local:** solo requiere un nombre de usuario (3–16 caracteres: letras, números y `_`).
- **UUID sin conexión:** se calcula de forma determinista con el estándar de Minecraft: UUID v3 (MD5) de `OfflinePlayer:<nombre>` (con los bits de versión 3 y variante RFC 4122). Se avisa al usuario de que cambiar el nombre cambia el UUID y, con ello, el inventario en mundos o servidores.
- **Parámetros de arranque:** `auth_player_name = <nombre>`, `auth_uuid = <uuid_offline>`, `auth_access_token = "0"`, `user_type = "legacy"`, `auth_xuid = ""`, `clientid = ""`, sin activar `is_demo_user` (arranca el juego completo).
- Funciona igual con Vanilla, Fabric, Quilt, NeoForge y Forge, y permite jugar en un jugador, LAN y servidores con `online-mode=false`.

---

## 5. Loaders

| Loader | Versiones | Instalación |
|---|---|---|
| Fabric ✔ | `https://meta.fabricmc.net/v2/versions/loader/<mc>` | `…/loader/<mc>/<loader>/profile/json` da un JSON con `inheritsFrom` |
| Quilt ✔ | `https://meta.quiltmc.org/v3/versions/loader/<mc>` | Igual: `…/<loader>/profile/json` |
| NeoForge ✔ | `https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge` | Instalador `https://maven.neoforged.net/releases/net/neoforged/neoforge/<v>/neoforge-<v>-installer.jar` |
| Forge ✔ | `https://files.minecraftforge.net/net/minecraftforge/forge/maven-metadata.json` y `promotions_slim.json` | `https://maven.minecraftforge.net/net/minecraftforge/forge/<mc>-<v>/forge-<mc>-<v>-installer.jar` |

- **Trampa de Quilt:** el primero de la lista puede ser beta (`0.31.0-beta.9` ✔). Elige por defecto el estable más reciente; las betas, tras una casilla.
- **Versiones de NeoForge:** `21.1.268` es para 1.21.1, y `26.4.1.5-beta` para 26.4.1 ✔. Regla: con el esquema antiguo `A.B.x` → `1.A.B` (`1.A` si B es 0); con el nuevo, el prefijo es la versión de Minecraft. Para 1.20.1, NeoForge usa otro artefacto ◇: ofrece Forge.
- **Instalador sin ventana** ✔: `java -jar neoforge-…-installer.jar --install-client <dir>` tardó 15 s y terminó bien. Necesita que en `<dir>` exista `launcher_profiles.json` con `{"profiles":{}}`. En Forge la opción es `--installClient <dir>`.
  - Ejecútalo sobre una carpeta de trabajo con la estructura de Mojang y luego mueve `libraries/` y el JSON resultante a los datos.
  - Usa el Java que pide esa versión de Minecraft, descargado por el launcher.
  - Forge antiguo sin `--installClient` ◇: si el `install_profile.json` lleva `versionInfo`, el instalador es del formato viejo; saca de ahí el JSON y la librería universal.
- **El nombre del jar importa:** Forge 1.20.1 y NeoForge 21.1 llevan `-DignoreList=…,${version_name}.jar` ✔. Por eso el jar de Minecraft del classpath debe llamarse exactamente `<version_name>.jar`; si no, lo esperable es un fallo por módulos duplicados ◇. El instalador no hace esa copia ✔: créala tú (enlace duro).
- Forge y NeoForge recientes cambian `mainClass` y argumentos ✔. No escribas a mano nada de eso: usa siempre su JSON.
- Las librerías pueden venir con `downloads.artifact` (Mojang, Forge) o solo con `name` + `url` base y hashes (Fabric) ✔.

---

## 6. Perfiles y skins

### 6.1 Perfiles de jugador locales
No requiere cuenta externa ni conexión a internet.
- El usuario crea uno o varios perfiles indicando únicamente su nombre (3–16 caracteres: letras, números y `_`).
- Su UUID se genera de forma determinista a partir de `OfflinePlayer:<nombre>` (UUID v3).
- Se guardan en `accounts.json`.
- Soporta varios perfiles, cambio rápido desde la barra lateral y perfil fijo por instancia.

### 6.2 Skins
Galería local de skins, vista previa 3D y modelo clásico o fino.

La vista 3D es un rasterizador propio por software (cajas con textura, vecino más próximo) que pinta en un `SharedPixelBuffer`. Solo redibuja al arrastrar. Valida que el PNG sea de 64×64 o 64×32.

---

## 7. Contenido y compatibilidad

### 7.1 Modrinth ✔
Base `https://api.modrinth.com/v2`. Límite de 300 peticiones por minuto: respeta `X-Ratelimit-Remaining` y `-Reset`. Exige un User-Agent que identifique la aplicación.

| Uso | Llamada |
|---|---|
| Buscar | `GET /search?query&facets&index&offset&limit` |
| Proyectos en bloque | `GET /projects?ids=[…]` |
| Versiones compatibles | `GET /project/<id>/version?loaders=[…]&game_versions=[…]` |
| Identificar ficheros | `POST /version_files` `{"hashes":[…],"algorithm":"sha1"}` |
| Actualizaciones en bloque | `POST /version_files/update` + `loaders`, `game_versions` |
| Categorías y loaders | `GET /tag/category`, `GET /tag/loader` |

- `facets` es una lista de listas: dentro es O, entre listas es Y. Ejemplo: `[["categories:fabric"],["versions:1.21.1"],["project_type:mod"]]`.
- Dependencias: `required`, `optional`, `incompatible`, `embedded`.
- Baja el fichero con `primary: true`; si no hay, el primero. Verifica sha512.
- El campo `version_type` no es de fiar solo: Iris `1.8.14-beta.1` figura como `release` ✔. Enseña siempre el número de versión.

### 7.2 CurseForge (opcional)
`https://api.curseforge.com/v1`, cabecera `x-api-key`; sin clave devuelve 403 ✔. Minecraft es el juego 432. La clave se inyecta al compilar o la pone el usuario en ajustes (no subirla al repositorio). Si `downloadUrl` viene vacío ◇, intenta construir la URL directa del CDN de CurseForge y, si falla, abre la página en el navegador para recoger el fichero.

### 7.3 Motor de compatibilidad
Es la función estrella. **La fuente de verdad es lo que dice cada jar**; la web solo completa.

**Leer cada jar**
| Loader | Fichero |
|---|---|
| Fabric | `fabric.mod.json` |
| Quilt | `quilt.mod.json` (Quilt también carga mods de Fabric) |
| NeoForge | `META-INF/neoforge.mods.toml` (antes de 1.20.5 ◇, `mods.toml`) |
| Forge | `META-INF/mods.toml`; hasta 1.12.2, `mcmod.info` |

- Lee también los mods **anidados**: Fabric los lista en `jars` (Sodium trae 6, Fabric API 49 ✔); Forge y NeoForge, en `META-INF/jarjar/metadata.json`. Sin esto verás dependencias "ausentes" que sí están.
- `provides` cuenta como presente: Sodium provee `indium`, y Fabric API provee `fabric` ✔.
- IDs integrados: `minecraft`, `java`, `fabricloader`, `quilt_loader`, `forge`, `neoforge`.
- `${file.jarVersion}` se resuelve con `Implementation-Version` del manifiesto.
- Sé tolerante: hay JSON con saltos de línea crudos o comentarios. Un jar ilegible es un aviso, nunca un cierre.
- Guarda el resultado en caché por hash.

**Rangos de versión: escribe dos analizadores propios**
- *Fabric*: una lista es O; los espacios dentro de un texto son Y. Operadores `>= <= > < = ~ ^ *` y comodines `x`. Casos reales que tienen que pasar ✔: `">=1.21- <1.21.2-"` (el guion final significa "incluye preliminares"), `["1.21","1.21.1"]`, `["0.8.x"]`, `"<=1.21-4.5"`, `"<3.0.22-1.21"`. Tras `+` se ignora: `0.8.15+mc1.21.1`.
- *Forge y NeoForge*: rangos de Maven: `[4,)`, `[1.20,1.21)`, `(,2.0]`, `[1.0]`. Un valor suelto es "preferida", no exacta.
- Si una versión no se puede analizar, el resultado es "no se puede comprobar", no un error.

**Diagnóstico**
| Nivel | Caso | Arreglo de un clic |
|---|---|---|
| Error | Loader equivocado | Buscar la versión del mod para tu loader |
| Error | Versión de Minecraft no admitida | Cambiar a la versión compatible |
| Error | Falta una dependencia obligatoria | Instalarla (con las suyas) |
| Error | Dependencia presente en versión incorrecta | Cambiarla a una que encaje |
| Error | `breaks` (Fabric), `incompatible` | Actualizar uno de los dos o desactivar uno |
| Error | Dos jars con el mismo ID | Conservar el más nuevo |
| Error | Java insuficiente | Usar el Java correcto |
| Aviso | `conflicts`, `discouraged`, falta un `recommends` | Ver detalle |
| Aviso | Mod solo de servidor en el cliente | Desactivar |
| Información | `suggests`, actualización disponible | Ver |

- Con Sinytra Connector presente ◇, un mod de Fabric en NeoForge pasa de error a aviso.
- El arreglo se propone como **plan**: "Se instalará Fabric API 0.116.19 y se actualizará Iris a 1.8.14". El usuario acepta y se aplica todo o nada.
- El resolutor recorre dependencias con detección de ciclos, elige la versión más nueva que cumpla todas las restricciones y, si no existe, explica qué dos mods chocan. No instala nada a medias.
- Se ejecuta al instalar, al cambiar versión o loader, al detectar cambios en `mods/` y antes de jugar. Con errores, el botón pasa a "Revisar 2 problemas", con "Jugar de todos modos" al lado: el usuario manda.
- **Simulador de cambio de versión:** "¿Puedo pasar a 26.4.1?" lista qué mods tienen versión, cuáles no y cuáles son dudosos, antes de tocar nada.

Objetivo: 200 mods analizados en menos de 1 s la primera vez y menos de 50 ms con caché.

### 7.4 Gestión
- Mods, packs de recursos, shaders y datapacks. Los datapacks van por mundo.
- Activar y desactivar (`.disabled`), quitar, actualizar uno o todos, elegir versión, **bloquear versión**, filtros y selección múltiple.
- Arrastrar jars a la ventana los instala y los identifica por hash.
- Al quitar un mod, ofrece quitar las dependencias que ya nadie usa.
- Antes de actualizar en bloque, guarda un punto de restauración de `mods/`. "Deshacer" lo recupera.
- Al instalar shaders sin Iris (u Oculus), ofrece instalarlo.
- Exportar la lista de mods como texto o Markdown.

### 7.5 Modpacks
| Formato | Importar | Exportar |
|---|---|---|
| `.mrpack` ✔ | Sí | Sí |
| ZIP de CurseForge | Sí, si hay clave | No |
| Instancia de Prism o MultiMC | Sí | No |
| `.minecraft` existente | Sí, copiando | — |

- `.mrpack`: ZIP con `modrinth.index.json` (`formatVersion`, `dependencies` con `minecraft` y `fabric-loader`/`quilt-loader`/`forge`/`neoforge`, `files[]` con `path`, `hashes`, `env`, `downloads`, `fileSize`) y las carpetas `overrides/` y `client-overrides/`. Omite los ficheros con `env.client = "unsupported"`.
- **Seguridad:** rechaza rutas absolutas, con `..`, con letra de unidad o enlaces que salgan de la instancia. Descarga siempre por HTTPS y limita el tamaño descomprimido.
- Al actualizar un modpack, conserva mundos, opciones y los mods que añadió el usuario, y enseña antes la diferencia.

### 7.6 Mods propios del launcher (estilo cliente)
El launcher soporta instalar y activar sus propios mods de cliente (al estilo Lunar / TLauncher) en cualquier instancia compatible (Fabric / NeoForge / Forge), de forma modular y sin interferir con el resto de mods del usuario:
- **HUD y utilidades:** FPS, coordenadas, keystrokes, estado de armadura y pociones, zoom, toggle sprint y fullbright, configurables desde la instancia o in-game.
- **Skins locales y cosméticos:** cargar la skin local del perfil en partida (sin depender de los servidores de Mojang) y soportar cosméticos/capas locales.
- **Gestión:** carpeta o catálogo propio de mods del cliente gestionados por el launcher, con interruptores por instancia para activar/desactivar cada módulo o el paquete completo.

---

## 8. Diseño

La referencia aprobada es `referencia/inicio.png`. `referencia/inicio.slint` es la maqueta (compilada y renderizada con Slint 1.19.1 ✔) y `referencia/arte.py` genera su arte. Sirven para copiar proporciones, biseles y color; el código final va en componentes limpios, no en posiciones absolutas. Para renderizar la maqueta: crea una carpeta con `ui/`, ejecuta ahí `arte.py` y añade las fuentes `jersey.ttf` y `atkinson.ttf`.

### 8.1 Idea
Un inventario de Minecraft en el End. Piedra del End (amarillo pálido) para destacar, obsidiana de fondo y verde de perla **solo** para la acción principal. El morado es un detalle de los coros, no el color de la aplicación.

El elemento propio es la **barra de acceso rápido**: nueve ranuras como la del juego, con tus instancias. Se eligen con 1–9 o la rueda, y se juega con Intro.

### 8.2 Prohibido
- Degradados, brillos, desenfoques, cristal, sombras difusas.
- Esquinas redondeadas (radio 0 siempre).
- Morado o azul neón como color dominante.
- Emojis como iconos, iconos de línea fina, ilustraciones genéricas.
- Rejillas de tarjetas idénticas con icono, título y texto. Tarjetas dentro de tarjetas.
- Textos de relleno: "Bienvenido de nuevo", "Eleva tu experiencia", "Potencia tu juego".
- Todo centrado, todo en mayúsculas, un título gigante sin función.
- Arte escalado a tamaños no enteros o suavizado.

### 8.3 Rejilla y bloque
- **Unidad: 2 px.** Todo borde, hueco y tamaño es múltiplo de 2. Espacios: 4, 8, 12, 16, 24, 32.
- Un bloque es: línea exterior oscura de 2 px, cara plana, borde interior claro de 2 px arriba e izquierda, y oscuro de 2 px abajo y derecha. **Hundido** invierte los dos.
- Botón: normal → en relieve; encima → cara un paso más clara, al instante; pulsado → hundido y contenido 2 px más abajo; foco → marco de 4 px del color del texto; desactivado → sin bisel, texto atenuado y motivo en el tooltip.
- Campos, ranuras, listas y barras de progreso van hundidos. Los botones, en relieve. Es la única regla de profundidad.
- Progreso: segmentos de 8 px, como la barra de experiencia.
- Iconos: 16×16 dibujados para el proyecto, a ×1, ×2 o ×3 con `image-rendering: pixelated`.
- Escala: automática o 100, 125, 150, 200 %.

### 8.4 Tipografía
| Uso | Fuente | Tamaño |
|---|---|---|
| Títulos, navegación, botones, ranuras | **Jersey 10** (OFL) | 20, 24, 40, 60 |
| Texto, listas, descripciones, ajustes | **Atkinson Hyperlegible Next** (OFL, variable) | 13, 14, 15 |
| Registro y argumentos | Monoespaciada del sistema | 13 |

Ambas cubren `áéíóúñ¿¡üÁÑ€…–·` ✔. Se incluyen en el binario:
`https://raw.githubusercontent.com/google/fonts/main/ofl/jersey10/Jersey10-Regular.ttf`
`https://raw.githubusercontent.com/google/fonts/main/ofl/atkinsonhyperlegiblenext/AtkinsonHyperlegibleNext%5Bwght%5D.ttf`

La fuente pixelada nunca se usa en párrafos ni por debajo de 20 px. Solo el título de la escena lleva sombra: una copia sólida desplazada 3 px. Opción de accesibilidad: usar la de lectura en todas partes.

### 8.5 Temas incluidos
Contraste calculado: todo el texto llega a 4,5:1 en fondo, panel y cara ✔.

| Token | End (por defecto) | Superficie (claro) | Nether | Piedra |
|---|---|---|---|---|
| `bg` | `#15121d` | `#d9d3c0` | `#1c1011` | `#2b2b2b` |
| `panel` | `#231e2e` | `#c8c0a9` | `#2b1819` | `#3a3a3a` |
| `raised` | `#342d43` | `#e8e3d3` | `#432627` | `#4c4c4c` |
| `text` | `#f1eee0` | `#2a2419` | `#f4e6d8` | `#f5f5f5` |
| `dim` | `#aaa2b8` | `#4f4738` | `#bfa197` | `#bdbdbd` |
| `accent` | `#e6e3a4` | `#6b4423` | `#f0b050` | `#ffe07a` |
| `action` | `#1b7360` | `#3f6b2a` | `#a63a22` | `#3c7a34` |
| `on-action` | `#f1eee0` | `#ffffff` | `#ffffff` | `#ffffff` |
| `danger` | `#e8837a` | `#8a271d` | `#f08a7c` | `#ffada5` |
| `warn` | `#e8b45a` | `#694000` | `#f0b050` | `#ffcf66` |
| `ok` | `#6fcf9f` | `#28541e` | `#7cc79a` | `#8fd98a` |

Los bordes salen de la cara: en End, claro `#51476a`, oscuro `#120f19`, línea `#08070b`; acción clara `#39b897` y oscura `#125244`. En los demás, calcula el claro mezclando un 25 % de blanco y el oscuro un 45 % de negro. El estado nunca se indica solo con color: lleva icono o texto.

### 8.6 Escenas
Cada instancia tiene una escena en la cabecera. Incluye al menos seis, originales, generadas por `xtask` con el método de `arte.py`: End, Superficie de día, Superficie de noche, Nether, Cueva y Océano. Colores planos, tres tonos por material, resolución base de 310×128 y escala entera. El usuario puede poner su propia imagen o una captura; se recorta sin deformar.

### 8.7 Movimiento
- Pulsar y pasar por encima: inmediato. Cambio de selección: 80 ms. Paneles: 120 ms, con pasos y no con curva suave.
- Una sola animación ambiental: algunas estrellas de la escena parpadean, a 2 fotogramas por segundo, y **solo con la ventana enfocada**.
- "Reducir movimiento" lo quita todo, y por defecto sigue al sistema.
- Sonidos de interfaz originales, opcionales y **desactivados** por defecto.

### 8.8 Textos
Frases cortas en segunda persona, con verbos concretos: "Instalar", "Reparar", "Abrir carpeta". Un error dice la causa y la salida:
> **Falta Fabric API.** Sodium la necesita para funcionar. [Instalar Fabric API]

Estados vacíos con acción: "Aún no tienes mods. Explora Modrinth o arrastra aquí un .jar".

---

## 9. Pantallas

Ventana de 1180×720, mínimo 960×600, con barra de título propia que permite arrastrar, ajustar a los bordes y hacer doble clic para maximizar. Ajuste para usar la del sistema. Navegación izquierda: Jugar, Instancias, Explorar, Aspecto, Servidores, Capturas, Ajustes; abajo, la cuenta.

**Primer uso** (3 pasos, todos se pueden saltar): idioma y tema con vista previa real → elegir nombre de jugador → crear la primera instancia o importar las de `.minecraft`, Prism o Modrinth si se detectan.

**Jugar.** Como la referencia: escena, nombre, resumen, botón Jugar, Editar, estado de los mods y barra de acceso rápido. El botón muestra el estado real: Instalar, Jugar, Descargando 43 %, En ejecución (con Detener), Revisar problemas. Bajo la barra, noticias de Mojang en una línea que se puede ocultar.

**Instancias.** Lista densa con icono, nombre, versión, loader, último uso y tiempo jugado. Grupos plegables, búsqueda, orden y menú contextual: jugar, editar, clonar, exportar, crear acceso directo, abrir carpeta, borrar. Crear: nombre, versión (releases; snapshots y antiguas tras casillas), loader con su versión recomendada, icono y escena.

**Editar instancia**, por pestañas:
- *Contenido*: mods, recursos y shaders, con el diagnóstico arriba si hay algo que decir.
- *Mundos*: icono, modo y última partida (leídos de `level.dat`); jugar directamente, copia de seguridad, restaurar, exportar, datapacks.
- *Rendimiento*: memoria con marcas útiles, Java, argumentos y perfiles de recolector.
- *Ventana y sistema*: resolución, pantalla completa, variables, GPU, órdenes previas y posteriores.
- *Aspecto*: icono, escena, color propio.
- *Registros*: en vivo, con filtros por nivel y búsqueda, e informes de fallo.
- *Versión*: cambiar Minecraft o loader con el simulador, y reparar.

Cada valor heredado del ajuste global se marca como tal y tiene "Volver al general".

**Explorar.** Mods, modpacks, recursos, shaders y datapacks. Arriba, **para qué instancia** se busca: filtra versión y loader automáticamente. Filtros a la izquierda y lista virtualizada con icono, descripción de una línea, descargas, fecha y botón Instalar o "Instalado". Detalle con descripción (Markdown sin HTML activo), galería, versiones, dependencias y enlaces. Instalar enseña el plan si arrastra dependencias.

**Aspecto.** Galería local de skins y vista 3D.

**Servidores.** Lee y escribe `servers.dat`. Icono, descripción, jugadores y latencia con el protocolo de estado ◇. "Entrar" arranca con Quick Play si la versión lo admite, o con `--server` y `--port` en las antiguas ◇.

**Capturas.** De todas las instancias, por fecha: ver, copiar, abrir carpeta, usar como escena, borrar. Las miniaturas se generan al vuelo y se guardan en caché.

**Ajustes.** General, Aspecto, Juego y memoria, Java, Descargas, Cuentas, Datos (tamaño por categoría y limpieza de lo no usado) y Acerca de. Buscador arriba. Los cambios se aplican al momento, sin botón Guardar.

**Panel de tareas.** Descargas e instalaciones con progreso, cancelar y reintentar. Notificación del sistema al terminar solo si la ventana no está enfocada.

**Paleta de órdenes** con Ctrl+K: instancias, ajustes y acciones.

**Teclado:** 1–9 ranura · Intro jugar · Ctrl+K paleta · Ctrl+N nueva instancia · Ctrl+F buscar · Ctrl+, ajustes · F5 recargar · Esc cerrar. Todo se puede usar sin ratón, con foco visible y etiquetas accesibles.

---

## 10. Personalización

- Tema: los cuatro incluidos y **editor propio** con vista previa en directo y aviso de contraste bajo.
- Temas como TOML en `themes/`, con recarga en caliente. Importar y exportar. Solo datos: ni código ni URLs.
- Color de acento, escena global o por instancia, imagen propia y su atenuación (plana).
- Densidad: cómoda o compacta. Navegación: con texto o solo iconos, a la izquierda o la derecha.
- Ordenar u ocultar secciones de la navegación. Elegir la pantalla de inicio.
- Mostrar u ocultar la barra rápida, las noticias, el tiempo jugado y la animación.
- Tamaño de interfaz y tipografía de lectura en todas partes.
- Iconos de instancia: 24 propios de 16×16, o cualquier imagen.
- Exportar todos los ajustes en un fichero, **sin claves de API**.

```toml
schema = 1
name = "Mi tema"
base = "end"            # lo que falte se hereda
[colors]
accent = "#e6e3a4"
action = "#1b7360"
[scene]
image = "fondo.png"     # ruta relativa al tema
dim = 0.2
```

---

## 11. Fallos y ayuda

Al fallar el juego, se analiza `crash-reports/`, `logs/latest.log` y `hs_err_pid*.log`. Reglas en un fichero de datos con patrón, explicación y arreglo. Mínimo: memoria agotada · versión de Java incorrecta (`UnsupportedClassVersionError`) · dependencia ausente · mods incompatibles · mod duplicado · fallo de Mixin (nombrando el mod) · controlador gráfico u OpenGL · mod del loader equivocado · fichero corrupto · mundo de una versión más nueva · falta de espacio o permisos.

Muestra primero la causa probable y el arreglo, y después el informe completo. Si no hay causa clara, dilo. **"Buscar el mod culpable"**: desactiva mods por mitades respetando dependencias, preguntando tras cada intento, y al final restaura el estado original.

Compartir registro: solo si el usuario pulsa, avisando de que se hará público y tras limpiar nombre de usuario del sistema, rutas personales e IPs.

---

## 12. Rendimiento y seguridad

**Objetivos (compilación release; mídelos y publica la cifra real, aunque no se cumplan)**
| | Objetivo |
|---|---|
| RAM en reposo, Linux y Windows | ≤ 70 MB |
| RAM del vigilante mientras se juega | ≤ 8 MB |
| CPU en reposo, sin animación | 0 % |
| Abrir hasta ver la ventana | ≤ 400 ms |
| Tamaño del binario | ≤ 25 MB |

- Iconos remotos: decodifica al tamaño mostrado, caché en disco y LRU en memoria de 16 MB como máximo.
- Listas siempre con `ListView`. Nada de temporizadores activos con la ventana oculta.
- Comprueba que cada efecto funciona con el renderer por software; los que no, no se usan.

**Seguridad**
- Solo HTTPS con validación. Hash comprobado siempre que se publique.
- ZIP: protección de rutas, enlaces y tamaño en **todas** las extracciones.
- Los ID y nombres de fichero remotos se sanean; en Windows, también `CON`, `NUL`, `:` y puntos finales.
- Sin telemetría. Discord Rich Presence existe y viene desactivado.

---

## 13. Pruebas y empaquetado

**Pruebas automáticas (sin red, con respuestas reales guardadas)**
- Reglas, herencia y argumentos: instantáneas de la orden final para 1.8.9, 1.12.2, 1.20.1 con Forge, 1.21.1 con NeoForge y Fabric, y 26.4.1, en Linux y Windows.
- Ambos analizadores de rangos, con los casos de 7.3 y tabla de comparaciones.
- Motor de compatibilidad: Sodium e Iris sin Fabric API; Iris anterior a 1.8.13 con Sodium 0.8.15 (`breaks` ✔); duplicados; ciclos; anidados.
- `.mrpack` malicioso con `../`. Descarga cortada, hash incorrecto y falta de red, con `wiremock`.
- Generación de UUID offline (`OfflinePlayer:<nombre>`) y validación de nombres de jugador.
- Migraciones de ajustes.

**Pruebas reales**
1. Instalar y arrancar 26.4.1 vanilla con una cuenta local hasta el menú.
2. Fabric 1.21.1 con Sodium, Iris y dependencias resueltas por el launcher.
3. NeoForge 1.21.1 con JEI. Forge 1.20.1. Vanilla 1.8.9 (Java 8).

Usa una carpeta de datos temporal (`ENDER_DATA_DIR`). **No toques `~/.minecraft`** del usuario.

**Visual**
- `slint-viewer 1.19.1` da `--check` y `--screenshot` sin pantalla ✔: `https://github.com/slint-ui/slint/releases/download/v1.19.1/slint-viewer-x86_64-unknown-linux-gnu.tar.gz`
- Captura cada pantalla en los cuatro temas, a 960×600 y 1180×720, con textos largos y listas vacías. Mira las imágenes y corrige recortes, solapes y desalineaciones.
- Para interacciones, el servidor MCP de Slint: `SLINT_EMIT_DEBUG_INFO=1 SLINT_MCP_PORT=9315 cargo run --features slint/mcp`.

**Calidad:** `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`.

**Distribución**
- GitHub Actions compila y prueba en `ubuntu` y `windows`, y publica con cada etiqueta. Compila Linux en una imagen antigua para no exigir una glibc reciente.
- Linux: AppImage, `.tar.gz` y `PKGBUILD`; `.desktop` e iconos. Windows: instalador por usuario, sin administrador, y ZIP portátil. Con icono, manifiesto DPI y `windows_subsystem = "windows"`.
- Asocia `.mrpack` y el esquema `ender://launch/<instancia>` para accesos directos. Un enlace externo siempre pide confirmación.
- Actualizador: comprueba, avisa y verifica la **firma** antes de instalar. Con AUR o Flatpak se desactiva solo.
- Sin firma de código, SmartScreen avisará: dilo en el README.

---

## 14. Fases

| Fase | Contenido | Se acepta cuando |
|---|---|---|
| 1. Base | Workspace, rutas, ajustes, HTTP, descargas, registro | Tests en verde |
| 2. Vanilla | Manifiesto, Java, librerías, assets, cuenta local, arranque, vigilante | 26.4.1 y 1.8.9 llegan al menú con cuenta local |
| 3. Diseño | Tokens, bloques, fuentes, iconos, escenas, pantalla Jugar | La captura está a la altura de la referencia |
| 4. Instancias | Crear, editar, clonar, borrar, ranuras, primer uso | Se crea y se juega sin tocar ficheros |
| 5. Loaders | Fabric, Quilt, NeoForge, Forge | Los cuatro arrancan |
| 6. Contenido | Modrinth, instalar, actualizar, Explorar | Sodium se instala con sus dependencias |
| 7. Compatibilidad | Lectura, rangos, resolutor, planes, simulador | Pasan todos los casos de la sección 13 |
| 8. Perfiles y cliente | Varios perfiles locales, selector rápido, galería local de skins, vista 3D y soporte para mods propios del cliente | Cambiar de nombre/perfil y activar módulos del cliente por instancia funciona |
| 9. Resto | Modpacks, mundos, servidores, capturas, fallos | Importa Fabulously Optimized y arranca |
| 10. Personalización | Editor de temas, ajustes, idiomas, accesibilidad | Todo lo de la sección 10 funciona |
| 11. Cierre | Rendimiento, empaquetado, CI, README | Cifras medidas y paquetes generados |

Si hay que recortar, recorta por el final y en este orden: Discord, sonidos, CurseForge, búsqueda del mod culpable, vista 3D. **Nunca** recortes compatibilidad, diseño, seguridad ni pruebas.

---

## 15. Lista de terminado

- [ ] Compila sin avisos en Linux; Windows compila en CI (o se dice que no se ha probado).
- [ ] Vanilla, Fabric, Quilt, NeoForge y Forge arrancan de verdad.
- [ ] Una instancia ya instalada arranca sin conexión.
- [ ] Instalar un mod trae sus dependencias y detecta conflictos.
- [ ] El simulador de cambio de versión da la lista correcta.
- [ ] Cerrar el juego registra el tiempo; un fallo abre el diagnóstico.
- [ ] Las capturas de todas las pantallas están revisadas, en los cuatro temas.
- [ ] No hay degradados, radios, desenfoques, emojis ni textos de relleno (búscalo también en el código).
- [ ] Español e inglés completos.
- [ ] RAM, arranque y tamaño medidos y anotados en el README.

---

## 16. Mensaje para empezar

> Lee `ENDER-LAUNCHER.md` entero y mira `referencia/inicio.png`. Construye el launcher completo siguiendo las fases en orden, sin parar a preguntarme lo que ya está decidido. Compila, prueba y revisa capturas en cada fase. Inicia un repositorio git y haz un commit local al cerrar cada una, sin subir nada. Al final, dime qué está probado, qué no y qué falta.
