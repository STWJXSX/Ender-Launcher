# Decisiones

Lo que `ENDER-LAUNCHER.md` dejaba abierto, o donde la realidad obligó a otra cosa.

## Recortes
- **Discord, sonidos y CurseForge no están.** Son los tres primeros de la lista de recortes. No aparecen en la interfaz.
- **Actualizador no incluido.** Hace falta la dirección del repositorio y una clave de firma. Hasta entonces tampoco aparece.
- **Módulos de cliente sin jar propio.** FPS, zoom, teclas y los demás instalan mods de Modrinth que encajan con cada versión. Un jar propio obligaría a mantener una compilación por versión y loader. Los jar que dejes en `client-mods/` se pueden activar en cada instancia.
- **Skin local mediante CustomSkinLoader**, por el mismo motivo. Solo la ve quien juega en ese equipo.

## Interfaz
- Escenas de 640×216 y no de 310×128: llenan la ventana de 1180 px a escala entera sin repetirse.
- Un icono remoto que aún no ha llegado se dibuja como una mesa de trabajo, para no dejar huecos.
- Las dependencias meramente sugeridas (`suggests`) no se avisan: sus ids internos no dicen nada útil. Las recomendadas sí.
- `Cambios en…` se salta en los módulos de cliente: la casilla ya es la confirmación, y se puede deshacer.

## Datos
- Las fechas se guardan en segundos Unix y se muestran en hora local.
- Los registros se comparten en mclo.gs, solo al pulsar el botón y después de quitar usuario, rutas e IP.
- La red se identifica como `ender-launcher/<versión>`, sin contacto.

## Compatibilidad
- **Excepciones de FML.** NeoForge acepta en 1.21.1 lo declarado para 1.21, y en 1.21.8 lo de 1.21.7; Forge 1.20.1 también tiene una. Están copiadas de `VersionSupportMatrix`, dentro de sus propios jar. JEI para NeoForge 1.21.1 depende de ello.
- **MixinExtras** cuenta como instalado con la versión que trae el jar de Fabric o Quilt.
- Forge se ofrece desde 1.6. Antes se instalaba modificando el jar del juego.
- El resolutor mira las 12 versiones más nuevas de cada mod. Si ninguna encaja lo dice, en vez de descargar cientos.

## Importar
- Se detectan `.minecraft`, Prism y MultiMC. La Modrinth App no: guarda sus instancias en SQLite, y no compensa otra dependencia.

## Sistema
- La búsqueda de registros SRV de los servidores solo funciona en Linux. En Windows hay que indicar el puerto si el servidor usa SRV.
- Hay una instancia por carpeta de datos: abrir otra vez el launcher trae la ventana que ya existe.
- Dentro de un AppImage, el vigilante y los accesos directos usan la ruta del AppImage y no la interna, que desaparece al desmontarse.
- La compilación final optimiza por tamaño (`opt-level = "z"`), salvo lo que pinta, descomprime y calcula hashes. Con velocidad en todo, el binario pasaba de 37 MB sin que se notara al usarlo.
- Que el sistema cierre el juego con una señal (códigos 130 y 143), por ejemplo al apagar el equipo, no cuenta como fallo.

## Licencias
- **Slint:** licencia gratuita (Royalty-free 2.0), porque el launcher es gratis. A cambio hay que mostrar su insignia: está en Ajustes, Acerca de, y no se puede quitar.
- La licencia del propio proyecto sigue sin elegir, por eso no hay `LICENSE`.
