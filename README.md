# Ender Launcher

Launcher de Minecraft: Java Edition para Linux y Windows. Un solo ejecutable nativo, sin navegador dentro.

[Instalar en Windows](#windows) · [Instalar en Linux](#linux) · [Última versión](https://github.com/STWJXSX/Ender-Launcher/releases/latest)

![Pantalla Jugar](docs/jugar.png)

- **Instancias** de Vanilla, Fabric, Quilt, NeoForge y Forge, cada una con sus mods, mundos, memoria y Java. El Java que pide cada versión se descarga solo.
- **Compatibilidad antes de jugar.** Lee lo que declara cada mod, avisa de lo que falta o choca y propone el arreglo. Un cambio se aplica entero o no se aplica, y se puede deshacer.
- **Simulador**: antes de cambiar de versión enseña qué mods la tienen.
- **Explorar** mods, modpacks, recursos, shaders y datapacks de Modrinth.
- **Si el juego falla**, el launcher vuelve con la causa probable. También puede buscar el mod culpable por mitades.
- **Aspecto**: cuatro temas, editor de temas, seis escenas y español e inglés.
- **Mientras juegas** se cierra: solo queda un vigilante pequeño que apunta el tiempo.

## Instalar

**[Descargar Ender Launcher 0.1.0](https://github.com/STWJXSX/Ender-Launcher/releases/tag/0.1.0)** · Windows y Linux de 64 bits (x86-64)

Esta versión inicia una nueva numeración para el launcher escrito en Rust. Si vienes de la 1.4.0, guarda una copia de tus mundos e instancias antes de cambiar de versión. Las descargas «Source code» contienen el código fuente.

### Windows

1. Descarga el [instalador para Windows](https://github.com/STWJXSX/Ender-Launcher/releases/download/0.1.0/ender-launcher-0.1.0-windows-x86_64-setup.exe).
2. Abre el archivo y sigue el asistente. Se instala para tu usuario y no requiere permisos de administrador.
3. Abre **Ender Launcher** desde el menú Inicio.

El instalador no está firmado y Windows puede mostrar un aviso de SmartScreen. Comprueba el origen y la suma SHA-256 antes de ejecutarlo.

**Versión portátil.** Descarga el [ZIP para Windows](https://github.com/STWJXSX/Ender-Launcher/releases/download/0.1.0/ender-launcher-0.1.0-windows-x86_64-portable.zip), extrae todo en una carpeta donde puedas escribir y abre `ender-launcher.exe`. Conserva `portable.txt` junto al ejecutable para que los datos se guarden en `data/`.

### Linux

Ambos paquetes de esta versión requieren **glibc 2.43 o posterior**. Comprueba tu versión con `getconf GNU_LIBC_VERSION`. Si es anterior, puedes [compilar desde el código fuente](#compilar).

**AppImage.** Descarga la [AppImage](https://github.com/STWJXSX/Ender-Launcher/releases/download/0.1.0/ender-launcher-0.1.0-linux-x86_64.AppImage) y abre una terminal en la carpeta de descarga.

```sh
chmod +x ender-launcher-0.1.0-linux-x86_64.AppImage
./ender-launcher-0.1.0-linux-x86_64.AppImage
```

**Instalación en el menú de aplicaciones.** Descarga el [paquete tar.gz](https://github.com/STWJXSX/Ender-Launcher/releases/download/0.1.0/ender-launcher-0.1.0-linux-x86_64.tar.gz) y ejecuta estos comandos desde la carpeta de descarga. Esta opción también sirve si la AppImage da un error de FUSE.

```sh
tar -xzf ender-launcher-0.1.0-linux-x86_64.tar.gz
cd ender-launcher-0.1.0-linux-x86_64
./install.sh
```

Abre **Ender Launcher** desde el menú o ejecuta `~/.local/bin/ender-launcher`. La instalación es para tu usuario y no requiere `sudo`.

En Arch y derivadas también puedes ejecutar `cd packaging/linux && makepkg -si` desde la raíz del repositorio.

### Verificar la descarga

Compara el resultado con la línea del mismo archivo en [SHA256SUMS](https://github.com/STWJXSX/Ender-Launcher/releases/download/0.1.0/SHA256SUMS). Sustituye el nombre si has elegido otro paquete.

**PowerShell**

```powershell
Get-FileHash .\ender-launcher-0.1.0-windows-x86_64-setup.exe -Algorithm SHA256
```

**Linux**

```sh
sha256sum ender-launcher-0.1.0-linux-x86_64.AppImage
```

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
