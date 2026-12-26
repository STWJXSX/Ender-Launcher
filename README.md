# Ender Launcher

Launcher de Minecraft: Java Edition para Linux y Windows. Un solo ejecutable nativo, sin navegador dentro.

![Pantalla Jugar](docs/jugar.png)

- **Instancias** de Vanilla, Fabric, Quilt, NeoForge y Forge, cada una con sus mods, mundos, memoria y Java. El Java que pide cada versión se descarga solo.
- **Compatibilidad antes de jugar.** Lee lo que declara cada mod, avisa de lo que falta o choca y propone el arreglo. Un cambio se aplica entero o no se aplica, y se puede deshacer.
- **Simulador**: antes de cambiar de versión enseña qué mods la tienen.
- **Explorar** mods, modpacks, recursos, shaders y datapacks de Modrinth.
- **Si el juego falla**, el launcher vuelve con la causa probable. También puede buscar el mod culpable por mitades.
- **Aspecto**: cuatro temas, editor de temas, seis escenas y español e inglés.
- **Mientras juegas** se cierra: solo queda un vigilante pequeño que apunta el tiempo.

## Instalar

Los paquetes los genera la integración continua con cada etiqueta `v*`.

| Sistema | Fichero |
|---|---|
| Linux | `.AppImage`, o `.tar.gz` con `install.sh` (sin root) |
| Arch y derivadas | `cd packaging/linux && makepkg -si` |
| Windows | `…-setup.exe` (sin administrador) o `…-portable.zip` |

**Windows avisará** con SmartScreen, porque el ejecutable no está firmado. Pulsa «Más información» y «Ejecutar de todas formas» solo si lo descargaste de un sitio de confianza; las sumas están en `SHA256SUMS`.

**Portátil:** con un fichero `portable.txt` junto al ejecutable, todo se guarda en `data/`.

## Jugar

El launcher usa perfiles locales, sin iniciar sesión. Sirven para un jugador, LAN y servidores que acepten jugadores sin cuenta. Minecraft es un juego de pago: necesitas tener una licencia para jugarlo.

| Tecla | Acción |
|---|---|
| `1`–`9`, `Intro` | Elegir instancia y jugar |
| `Ctrl+K` | Buscar cualquier cosa |
| `Ctrl+N` | Crear instancia |
| `Ctrl+F` | Buscar en la pantalla |
| `Ctrl+,` | Ajustes |
| `F5` | Recargar |
| `Esc` | Volver o cerrar |

También se pueden arrastrar a la ventana ficheros `.jar`, `.mrpack` y `.zip`.

## Rendimiento

Medido en Linux con la compilación final, a 1180×720, dentro de un escritorio Wayland virtual.

| | Objetivo | Medido |
|---|---|---|
| RAM en reposo | ≤ 70 MB | 41 MB |
| RAM del vigilante | ≤ 8 MB | 8,5 MB (5,1 sin contar lo compartido): **no llega**, por poco |
| CPU en reposo | 0 % | 0 % en 15 s |
| Hasta ver la ventana | ≤ 400 ms | unos 40 ms |
| Tamaño del binario | ≤ 25 MB | 26,8 MB: **no llega**, por poco |

En Windows no se ha medido. Los paquetes comprimidos ocupan unos 12 MB.

## Compilar

Hace falta Rust estable, CMake y un compilador de C.

```sh
cargo run --release -p ender-launcher
cargo test --workspace
cargo xtask art     # regenera iconos, escenas y logo
cargo xtask i18n    # extrae textos y comprueba que el inglés está completo
```

Para probar sin tocar tus datos, define `ENDER_DATA_DIR` con una carpeta temporal.

- `crates/ender-core`: la lógica, sin interfaz.
- `crates/ender-launcher`: la ventana y el vigilante.
- `xtask`: dibuja todo el arte por código y extrae traducciones.
- `packaging`: instaladores e iconos.

Lo que la especificación dejaba abierto está en [DECISIONES.md](DECISIONES.md).

## Privacidad

Sin telemetría. Solo se conecta a Mojang, los loaders, Modrinth, los servidores que añadas y, si pulsas Compartir, mclo.gs.

## Créditos

Fuentes Jersey 10 y Atkinson Hyperlegible Next, con licencia OFL. Interfaz hecha con [Slint](https://slint.dev), con su licencia gratuita (Royalty-free 2.0).

No es un producto oficial de Minecraft. No está aprobado por Mojang ni Microsoft, ni asociado a ellos.
